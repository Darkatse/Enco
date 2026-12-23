//! Restore persisted references and settle them.
//!
//! A node that runs nothing yet first follows through the accepted registrations, which the
//! node that founds the Space offers itself.
use super::registration::Untaken;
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
    own: Option<Arc<NodeRegistration>>,
}

impl FirstStart<'_> {
    /// The Space's intent to prepare the first registration on: the names this host reserves,
    /// and nothing registered.
    pub fn baseline(&self) -> Result<RegisteredIntent, RegistryError> {
        // No registration is accepted yet, so no unit was changed by a node to name.
        self.state
            .registered_intent(&self.deps.factory, None)?
            .named(&BTreeMap::new())
    }

    /// What the node registers of its own intent so far.
    ///
    /// That is nothing, unless an earlier first start committed it and the control plane then
    /// did not take the Space's first registration.
    pub fn node_intent(&self) -> RegisteredNodeIntent {
        self.state.node_intent(self.state.node_history.latest())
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
        let mut history = self.state.node_history.clone();
        if let Some(own) = &self.own {
            history.add(own.clone());
        }
        Ok(ActiveNode::of(&history)?.settings)
    }
}

pub(super) async fn open<E>(
    deps: &RegistryDeps,
    first: impl AsyncFnOnce(&mut FirstStart<'_>) -> Result<RegistrationRequest, E>,
    registry_error: &impl Fn(RegistryError) -> E,
) -> Result<(State, ActiveConfig), E> {
    let mut state = restore(deps).await.map_err(registry_error)?;
    if state.followed_through().is_none() {
        // No registration is accepted yet on the node that founds the Space, which offers the
        // first one. A node that joined finds that one accepted, for a ticket comes from a node
        // that has started; so does a founder that stopped before it followed its own.
        if state.latest().is_none() {
            let mut start = FirstStart {
                deps,
                state: &state,
                own: None,
            };
            let request = first(&mut start).await?;
            let own = start.own;
            offer_first(deps, &mut state, own, request)
                .await
                .map_err(registry_error)?;
        }
        first_follow(deps, &mut state)
            .await
            .map_err(registry_error)?;
    }
    let config = configuration::active(deps, &state)
        .and_then(|config| {
            config.ok_or_else(|| {
                RegistryError::Bootstrap("the registrations bring no configuration".into())
            })
        })
        .map_err(registry_error)?;
    let references: Vec<_> = state.node.plugins.values().cloned().collect();
    factory::retain(deps, &references)
        .await
        .map_err(registry_error)?;
    state.release();
    cleanup_artifacts(deps, &state).await;
    Ok((state, config))
}

/// The state as the store holds it, with the code its references name loaded and at rest.
///
/// The accepted registrations this node has not followed through are read and left for the
/// catch-up that follows: a node that has followed before starts on what it ran.
async fn restore(deps: &RegistryDeps) -> Result<State, RegistryError> {
    let mut state = State::new(
        deps.store.registry().await?,
        deps.store.node(),
        &deps.factory,
    );
    state.read(deps.store.unfollowed().await?);
    factory::load(deps, &mut state).await?;
    settle::settle(deps, &mut state).await?;
    load_retained(deps, &mut state).await?;
    Ok(state)
}

/// Check the Space's first registration and have the control plane accept it, after `own`,
/// the change to the node's own intent admitted with it, is committed.
///
/// Whatever fails a check fails before anything is committed.
async fn offer_first(
    deps: &RegistryDeps,
    state: &mut State,
    own: Option<Arc<NodeRegistration>>,
    request: RegistrationRequest,
) -> Result<(), RegistryError> {
    let plan = registration::plan(deps, &state.history, request).await?;
    let draft = state.draft(&plan.history, plan.registration.id)?;
    let target = catch_up::prepare(deps, draft, &plan.brought).await?;
    let candidate = registration::candidate(deps, state, &plan.history, target)
        .map_err(Untaken::of_registration)?;
    let command = registration::offer(deps, state, &plan, candidate).await?;
    if let Some(own) = own {
        node::commit(deps, state, own).await?;
    }
    let decision = deps.store.register(command, &plan.registration).await;
    registration::accepted(deps, state, command, decision).await
}

/// Move a node that runs nothing yet to the target of the accepted registrations, and bring
/// its references to rest.
///
/// The target is put together and admitted as any other is, without probing its uses: a first
/// start makes no real call, so that a Space can be founded offline. A failure leaves the node
/// with nothing to run, so it does not start.
async fn first_follow(deps: &RegistryDeps, state: &mut State) -> Result<(), RegistryError> {
    state.read(deps.store.unfollowed().await?);
    let target = match state.admitted() {
        Some(admitted) => admitted.clone(),
        None => {
            let latest = state
                .latest_unfollowed()
                .ok_or(RegistryError::NoRegistrations)?;
            let draft = state.draft(&state.history, latest)?;
            let target = catch_up::prepare(deps, draft, &registration::Brought::new()).await?;
            // Nothing else moves the node before it has started, so the target stays current.
            let candidate = registration::candidate(deps, state, &state.history, target)
                .map_err(Untaken::of_registration)?;
            registration::admit(deps, state, &candidate)
                .await
                .map_err(Untaken::of_registration)?;
            candidate.into_target()
        }
    };
    follow::write(deps, state, target).await?;
    settle::settle(deps, state).await?;
    Ok(())
}

/// Load what the references name besides what runs, which is the rollback targets, as far as
/// it loads.
///
/// It follows settling, which has loaded or recovered every active reference: none of them
/// is loaded again here.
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
