//! Mechanical recovery: a plugin whose code cannot run here goes back to its retained rollback
//! target, then to this host's factory code.
//!
//! It follows this node's references and never the intent.
use super::references::{self, Change};
use super::*;
use std::collections::BTreeSet;

/// Why a reference's component could not be loaded on this node.
pub(super) enum Unloaded {
    /// Neither this node nor any member that answered gave the component bytes; not a fault of
    /// the generation.
    Unobtained,
    /// The component bytes failed to load with the settings: an attributable generation fault.
    Failed(Failure),
}

/// Code a plugin may go back to, with what loading it takes.
pub(super) struct Fallback {
    pub reference: PluginActivation,
    artifact: ContentHash,
    settings: PluginSettings,
    loaded: Option<Loaded>,
}

/// Where the recovery of one plugin ends.
pub(super) struct Recovery {
    /// The reference it reached with the code loaded for it; none when nothing can run.
    reached: Option<(PluginActivation, Loaded)>,
    /// The generations it found unable to load.
    failed: Vec<(GenerationCode, Failure)>,
}

impl Recovery {
    /// The code the plugin goes back to; none when nothing can run.
    pub fn code(&self) -> Option<PluginCode> {
        let (reference, _) = self.reached.as_ref()?;
        Some(reference.code())
    }
}

impl Change {
    /// Leave `plugin` where `recovery` ended, with nothing further to go back to.
    pub fn recover(&mut self, plugin: PluginRecord, recovery: Recovery) {
        let id = plugin.id;
        self.write.failed.extend(recovery.failed);
        self.write.references.plugins.push(PluginRecord {
            active: recovery.reached.as_ref().map(|(reference, _)| *reference),
            rollback_target: None,
            ..plugin
        });
        let loaded = recovery.reached.map(|(reference, loaded)| {
            let code = reference.code();
            (CodeRef { plugin: id, code }, loaded)
        });
        self.loaded.extend(loaded);
    }
}

/// What `plugin` may go back to, in order: its rollback target, then this host's factory code,
/// without code that failed here.
pub(super) fn fallbacks(
    state: &State,
    plugin: &PluginRecord,
) -> Result<Vec<Fallback>, RegistryError> {
    let factory = state.factory.get(&plugin.id);
    let factory = factory.map(|artifact| PluginActivation::Factory {
        artifact: *artifact,
        registration: None,
    });
    let mut fallbacks = Vec::new();
    for reference in [plugin.rollback_target, factory].into_iter().flatten() {
        let code = CodeRef {
            plugin: plugin.id,
            code: reference.code(),
        };
        let failed = matches!(state.health(code), Some(Health::Failed { .. }));
        if failed || Some(reference) == plugin.active {
            continue;
        }
        let (artifact, settings) = state.history.content(code)?;
        fallbacks.push(Fallback {
            loaded: state.loaded.get(&code).cloned(),
            reference,
            artifact,
            settings,
        });
    }
    Ok(fallbacks)
}

/// Recover `plugin` to the first of `fallbacks` that loads.
pub(super) async fn recover(
    deps: &RegistryDeps,
    plugin: PluginId,
    fallbacks: Vec<Fallback>,
) -> Result<Recovery, RegistryError> {
    let mut failed = Vec::new();
    for fallback in fallbacks {
        let Fallback {
            reference,
            artifact,
            settings,
            loaded,
        } = fallback;
        match load(deps, &artifact, &settings, loaded).await? {
            Ok(loaded) => {
                return Ok(Recovery {
                    reached: Some((reference, loaded)),
                    failed,
                });
            }
            Err(Unloaded::Unobtained) => {}
            // Factory code is never on trial, so only a generation records the failure.
            Err(Unloaded::Failed(failure)) => {
                let generation = reference.code().generation(plugin);
                failed.extend(generation.map(|code| (code, failure)));
            }
        }
    }
    Ok(Recovery {
        reached: None,
        failed,
    })
}

/// Load component bytes with their settings, unless `cached` is what they loaded before.
///
/// The bytes must still be readable even then. Storage failures propagate; unobtained bytes
/// recover without a health fault, while an incompatible component is an attributable load
/// failure.
async fn load(
    deps: &RegistryDeps,
    artifact: &ContentHash,
    settings: &PluginSettings,
    cached: Option<Loaded>,
) -> Result<Result<Loaded, Unloaded>, RegistryError> {
    let bytes = match fit::artifact(deps, artifact).await {
        Ok(bytes) => bytes,
        Err(FetchError::Unobtained(error)) => {
            tracing::warn!(%error, "referenced component bytes could not be obtained");
            return Ok(Err(Unloaded::Unobtained));
        }
        Err(FetchError::Store(error)) => return Err(error.into()),
    };
    if let Some(loaded) = cached {
        return Ok(Ok(loaded));
    }
    Ok(deps
        .runtime
        .load(&bytes, settings)
        .await
        .map_err(|error| Unloaded::Failed(load_failure(error.to_string()))))
}

pub(super) fn load_failure(message: String) -> Failure {
    Failure {
        code: code::PLUGIN_LOAD.into(),
        message,
        retryable: false,
    }
}

/// Load `code`, which a reference on this node names.
pub(super) async fn load_referenced(
    deps: &RegistryDeps,
    state: &State,
    code: CodeRef,
) -> Result<Result<Loaded, Unloaded>, RegistryError> {
    let (artifact, settings) = state.history.content(code)?;
    load(deps, &artifact, &settings, None).await
}

/// Load the code each active reference names, and recover the plugins whose code cannot load.
///
/// `waiting` are the plugins whose reference aligning is about to move: one whose code cannot
/// load is left as it is, for aligning to move.
pub(super) async fn restore(
    deps: &RegistryDeps,
    state: &mut State,
    waiting: &BTreeSet<PluginId>,
) -> Result<(), RegistryError> {
    for plugin in state.node.plugins.values().cloned().collect::<Vec<_>>() {
        let Some(active) = state.active(plugin.id) else {
            continue;
        };
        if state.loaded.contains_key(&active) {
            continue;
        }
        match load_referenced(deps, state, active).await? {
            Ok(loaded) => {
                state.loaded.insert(active, loaded);
            }
            Err(_) if waiting.contains(&plugin.id) => {}
            Err(unloaded) => {
                let fallbacks = fallbacks(state, &plugin)?;
                let recovery = recover(deps, plugin.id, fallbacks).await?;
                let mut change = Change::default();
                change.recover(plugin, recovery);
                if let (Unloaded::Failed(failure), Some(code)) = (unloaded, active.generation()) {
                    change.write.failed.push((code, failure));
                }
                references::activate(deps, state, change).await?;
            }
        }
    }
    Ok(())
}
