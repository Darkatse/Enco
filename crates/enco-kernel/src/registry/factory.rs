//! Factory code is host content, identified by its bytes; a registration chooses to follow it,
//! and each node runs its own host's.
use super::*;

/// Load this host's factory code and check that each runs as itself, with empty settings.
///
/// Following the host registers that pair, a reference aligns to it, recovery falls back on
/// it and safe mode runs it, none of them checking again. So a host whose factory code does
/// not pass the check a registration makes does not start.
///
/// Nothing is recorded, because every node derives the same identity from the same bytes.
pub(super) async fn load(deps: &RegistryDeps, state: &mut State) -> Result<(), RegistryError> {
    let names = state.history.names(state.latest());
    let running = state.running_names();
    for factory in &deps.factory {
        if names
            .get(&factory.name)
            .or(running.get(&factory.name))
            .is_some_and(|id| *id != factory.id)
        {
            return Err(RegistryError::FactoryIdentity(factory.name.clone()));
        }
        let itself = PluginSettings::default();
        let loaded = registration::fit(deps.runtime.as_ref(), factory.artifact, &itself)
            .await
            .map_err(|unfit| rejected(unfit.cause(&factory.name, Proposed::Factory)))?;
        let artifact = state.factory[&factory.id];
        state.loaded.insert(
            CodeRef {
                plugin: factory.id,
                code: PluginCode::Factory { artifact },
            },
            loaded,
        );
    }
    Ok(())
}

/// Embedded bytes a reference runs as factory code, as itself or with a generation's settings,
/// are written as a file for a later host.
///
/// The bytes of a source directory were written when it was registered.
pub(super) async fn retain(
    deps: &RegistryDeps,
    plugins: &[PluginRecord],
) -> Result<(), RegistryError> {
    for factory in &deps.factory {
        let hash = ContentHash::of(factory.artifact);
        let referenced = plugins
            .iter()
            .flat_map(|plugin| [plugin.active, plugin.rollback_target])
            .flatten()
            .any(|reference| reference.code().factory() == Some(hash));
        if referenced {
            deps.store.put_artifact(factory.artifact).await?;
        }
    }
    Ok(())
}
