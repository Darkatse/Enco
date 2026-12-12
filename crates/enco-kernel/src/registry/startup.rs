//! Restore persisted references, follow what was registered since and settle; only a first
//! start consumes registrations the host prepares.
use super::*;
use crate::NodeSettings;
use std::collections::BTreeSet;

/// The first registrations of a home, prepared before either is committed.
///
/// The host prepares the Space's first registration through it, and may first have a change
/// to the node's own intent admitted. Nothing is in effect before the Space's first
/// registration, so the node's own cannot stand by itself here: it is committed only once the
/// Space's is admitted too, and right before it.
pub struct FirstStart<'a> {
    deps: &'a RegistryDeps,
    state: &'a State,
    /// The change to the node's own intent, admitted and not yet committed.
    own: Option<NodeRegistration>,
}

impl FirstStart<'_> {
    /// The Space's intent to prepare the first registration on: the names this host reserves,
    /// and nothing registered.
    pub fn baseline(&self) -> Result<RegisteredIntent, RegistryError> {
        self.state.registered_intent(&self.deps.factory, None)
    }

    /// What the node registers of its own intent so far.
    ///
    /// That is nothing, unless an earlier first start committed it and the control plane then
    /// did not take the Space's first registration.
    pub fn node_intent(&self) -> RegisteredNodeIntent {
        self.state.node_intent_at(None)
    }

    /// Admit the change to the node's own intent, to be committed with the Space's first
    /// registration; nothing is written.
    pub fn admit_node_intent(
        &mut self,
        request: NodeRegistrationRequest,
    ) -> Result<(), RegistryError> {
        self.own = Some(node::admit(self.deps, self.state, request)?);
        Ok(())
    }

    /// The settings the node's own configuration holds once what was admitted stands.
    pub fn node_settings(&self) -> Result<NodeSettings, RegistryError> {
        Ok(self.state.active_node(self.own.as_ref())?.settings)
    }
}

pub(super) async fn open<E>(
    deps: &RegistryDeps,
    first: impl AsyncFnOnce(&mut FirstStart<'_>) -> Result<RegistrationRequest, E>,
    registry_error: &impl Fn(RegistryError) -> E,
) -> Result<(State, ActiveConfig), E> {
    let (mut state, current) = restore(deps).await.map_err(registry_error)?;
    let config = match current {
        Some(config) => config,
        None => {
            let mut start = FirstStart {
                deps,
                state: &state,
                own: None,
            };
            let request = first(&mut start).await?;
            let own = start.own;
            register(deps, &mut state, own, request)
                .await
                .map_err(registry_error)?
        }
    };
    let references: Vec<_> = state.node.plugins.values().cloned().collect();
    factory::retain(deps, &references)
        .await
        .map_err(registry_error)?;
    state.release();
    cleanup_artifacts(deps, &state).await;
    Ok((state, config))
}

async fn restore(deps: &RegistryDeps) -> Result<(State, Option<ActiveConfig>), RegistryError> {
    let node = deps.store.node().await?;
    let mut state = State::new(deps.store.registry().await?, node, &deps.factory);
    // A registration accepted before a crash kept this node from following it is followed now;
    // the code its references name is loaded with the rest. One this host cannot follow leaves
    // the node where it was, as when catching up, and the node starts.
    match follow::unfollowed(deps, &mut state).await {
        Ok(()) => {}
        Err(error @ RegistryError::FactoryNotShipped(_)) => {
            state.catch_up_failure = Some(error);
        }
        Err(error) => return Err(error),
    }
    factory::load(deps, &mut state).await?;
    load_retained(deps, &mut state).await?;
    settle::settle(deps, &mut state).await?;
    let current = configuration::active(deps, &state)?;
    Ok((state, current))
}

/// Check the Space's first registration, then commit `own`, the change to the node's own
/// intent admitted with it, and the Space's, in that order.
///
/// Whatever fails a check fails before anything is committed.
async fn register(
    deps: &RegistryDeps,
    state: &mut State,
    own: Option<NodeRegistration>,
    request: RegistrationRequest,
) -> Result<ActiveConfig, RegistryError> {
    let plan = registration::plan(deps, state, None, request).await?;
    let prepared = registration::prepare(deps, plan).await?;
    let candidate = registration::candidate(deps, state, &prepared)?;
    let offer = registration::offer(deps, state, prepared, candidate).await?;
    if let Some(own) = own {
        node::commit(deps, state, own).await?;
    }
    let decision = deps
        .store
        .register(offer.command, &offer.registration)
        .await;
    registration::accepted(deps, state, offer.command, decision).await?;
    follow::unfollowed(deps, state).await?;
    state.loaded.extend(offer.loaded);
    settle::settle(deps, state).await?;
    configuration::active(deps, state)?
        .ok_or_else(|| RegistryError::Bootstrap("initial registration has no configuration".into()))
}

/// Load what the persisted references name, rollback targets included, as far as it loads;
/// settling recovers the active references that did not.
async fn load_retained(deps: &RegistryDeps, state: &mut State) -> Result<(), RegistryError> {
    let codes: BTreeSet<_> = state.referenced().collect();
    for code in codes {
        if state.loaded.contains_key(&code) {
            continue;
        }
        if let Ok(loaded) = activation::load(deps, state, code, None).await? {
            state.loaded.insert(code, loaded);
        }
    }
    Ok(())
}
