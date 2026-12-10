//! Restore persisted references and follow what was registered since; only first boot consumes
//! a host-prepared registration.
use super::*;
use std::collections::BTreeSet;

pub(super) async fn open<E, F>(
    deps: &RegistryDeps,
    bootstrap: impl FnOnce(RegisteredIntent) -> F,
    registry_error: &impl Fn(RegistryError) -> E,
) -> Result<(State, ActiveConfig), E>
where
    F: std::future::Future<Output = Result<RegistrationRequest, E>>,
{
    let (mut state, current) = restore(deps).await.map_err(registry_error)?;
    let config = match current {
        Some(config) => config,
        None => {
            let request = bootstrap(
                state
                    .registered_intent(&deps.factory, None)
                    .map_err(registry_error)?,
            )
            .await?;
            register(deps, &mut state, request)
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
    let node_name = deps.store.node().await?.name;
    let mut state = State::new(deps.store.registry().await?, node_name);
    // A registration accepted before a crash kept this node from following it is followed now;
    // the code its references name is loaded with the rest.
    follow::unfollowed(deps, &mut state).await?;
    factory::load(deps, &mut state).await?;
    load_retained(deps, &mut state).await?;
    let current = configuration::active(deps, &state)?;
    activation::restore(deps, &mut state).await?;
    Ok((state, current))
}

async fn register(
    deps: &RegistryDeps,
    state: &mut State,
    request: RegistrationRequest,
) -> Result<ActiveConfig, RegistryError> {
    let plan = registration::plan(deps, state, None, request).await?;
    let prepared = registration::prepare(deps, plan).await?;
    let offer = registration::offer(deps, state, prepared).await?;
    let decision = deps
        .store
        .register(offer.command, &offer.registration)
        .await;
    registration::accepted(deps, state, offer.command, decision).await?;
    follow::unfollowed(deps, state).await?;
    state.loaded.extend(offer.loaded);
    configuration::active(deps, state)?
        .ok_or_else(|| RegistryError::Bootstrap("initial registration has no configuration".into()))
}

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
