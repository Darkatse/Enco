//! Recovery follows retained references and never reconstructs intent.
use super::*;
use crate::ActivationWrite;
use std::collections::BTreeSet;

/// Why a reference's component could not be loaded on this node.
pub(super) enum Unloaded {
    /// Neither this node nor any member that answered gave the component bytes; not a fault of
    /// the generation.
    Unobtained,
    /// The component bytes failed to load with the settings: an attributable generation fault.
    Failed(Failure),
}

pub(super) struct Recovery {
    /// The plugin recovering.
    pub plugin: PluginId,
    /// The reference recovery reaches, with what it loaded.
    pub target: Option<(PluginActivation, Loaded)>,
    pub failed: Vec<(GenerationCode, Failure)>,
}

impl Recovery {
    /// The code recovery reaches and what it loaded, absent when nothing can run.
    pub fn loaded(self) -> Option<(CodeRef, Loaded)> {
        let (reference, loaded) = self.target?;
        Some((
            CodeRef {
                plugin: self.plugin,
                code: reference.code(),
            },
            loaded,
        ))
    }
}

pub(super) struct Candidate {
    reference: PluginActivation,
    artifact: ContentHash,
    settings: PluginSettings,
    failed: bool,
    loaded: Option<Loaded>,
}

/// One follow of this node, as the owner's rollback undoes it: the registrations after
/// `after` through `through`.
pub(super) struct Follow {
    /// The registration the node had followed through before it.
    after: RegistrationId,
    /// The registration it followed through.
    through: RegistrationId,
}

impl Follow {
    /// Whether the follow wrote a reference that names `registration`.
    fn wrote(&self, registration: Option<RegistrationId>) -> bool {
        registration.is_some_and(|id| self.after < id && id <= self.through)
    }
}

/// The retained rollback target, then this host's factory code, without any that `undone`
/// wrote.
///
/// The owner's rollback of a follow passes it as `undone`, so it never lands on settings the
/// follow brought, on another host's factory code; automatic recovery passes none.
pub(super) fn candidates(
    state: &State,
    plugin: &PluginRecord,
    undone: Option<&Follow>,
) -> Result<Vec<Candidate>, RegistryError> {
    let factory = state
        .factory
        .get(&plugin.id)
        .map(|artifact| PluginActivation::Factory {
            artifact: *artifact,
            registration: None,
        });
    let mut seen = Vec::new();
    [plugin.rollback_target, factory]
        .into_iter()
        .flatten()
        .filter(|reference| {
            if Some(*reference) == plugin.active
                || seen.contains(reference)
                || undone.is_some_and(|undone| undone.wrote(reference.registration()))
            {
                return false;
            }
            seen.push(*reference);
            true
        })
        .map(|reference| {
            let code = CodeRef {
                plugin: plugin.id,
                code: reference.code(),
            };
            let (artifact, settings) = state.content(code)?;
            Ok(Candidate {
                failed: matches!(state.health(code), Some(Health::Failed { .. })),
                loaded: state.loaded.get(&code).cloned(),
                artifact,
                settings,
                reference,
            })
        })
        .collect()
}

/// Try the candidates of `plugin` in order; the first that loads is what recovery reaches.
pub(super) async fn prepare(
    deps: &RegistryDeps,
    plugin: PluginId,
    candidates: Vec<Candidate>,
) -> Result<Recovery, RegistryError> {
    let mut recovery = Recovery {
        plugin,
        target: None,
        failed: Vec::new(),
    };
    for candidate in candidates {
        if candidate.failed {
            continue;
        }
        let loaded = compile(
            deps,
            &candidate.artifact,
            &candidate.settings,
            candidate.loaded,
        )
        .await?;
        match loaded {
            Ok(loaded) => {
                recovery.target = Some((candidate.reference, loaded));
                break;
            }
            Err(Unloaded::Unobtained) => {}
            // Factory code is never on trial, so only a generation records the failure.
            Err(Unloaded::Failed(failure)) => {
                if let Some(code) = candidate.reference.code().generation(plugin) {
                    recovery.failed.push((code, failure));
                }
            }
        }
    }
    Ok(recovery)
}

/// Every recovery writes retained factory bytes before its new references.
pub(super) async fn commit(
    deps: &RegistryDeps,
    state: &mut State,
    change: &ActivationWrite,
) -> Result<(), RegistryError> {
    let result = async {
        factory::retain(deps, &change.plugins).await?;
        deps.store.activate(change).await?;
        Ok(())
    }
    .await;
    if let Err(error) = result {
        return Err(cleanup_failed_write(deps, state, error).await);
    }
    state.activated(change);
    Ok(())
}

/// Storage failures propagate; unobtained bytes recover without a health fault, while an
/// incompatible component is an attributable load failure.
pub(super) async fn load(
    deps: &RegistryDeps,
    state: &State,
    code: CodeRef,
    cached: Option<Loaded>,
) -> Result<Result<Loaded, Unloaded>, RegistryError> {
    let (artifact, settings) = state.content(code)?;
    compile(deps, &artifact, &settings, cached).await
}

/// The artifact must still be readable even when a compiled copy is cached.
async fn compile(
    deps: &RegistryDeps,
    artifact: &ContentHash,
    settings: &PluginSettings,
    cached: Option<Loaded>,
) -> Result<Result<Loaded, Unloaded>, RegistryError> {
    let bytes = match super::registration::artifact(deps, artifact).await {
        Ok(bytes) => bytes,
        Err(RegistryError::Store(error @ StoreError::ArtifactUnobtained { .. })) => {
            tracing::warn!(%error, "referenced component bytes could not be obtained");
            return Ok(Err(Unloaded::Unobtained));
        }
        Err(error) => return Err(error),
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

/// Load the code each active reference names, and recover the references whose code cannot
/// load; whether any reference moved.
///
/// `waiting` are the plugins whose reference aligning is about to move: one whose code cannot
/// load is left as it is, for aligning to move.
pub(super) async fn restore(
    deps: &RegistryDeps,
    state: &mut State,
    waiting: &BTreeSet<PluginId>,
) -> Result<bool, RegistryError> {
    let mut moved = false;
    for plugin in state.node.plugins.values().cloned().collect::<Vec<_>>() {
        let Some(active) = state.active(plugin.id) else {
            continue;
        };
        if state.loaded.contains_key(&active) {
            continue;
        }
        match load(deps, state, active, None).await? {
            Ok(loaded) => {
                state.loaded.insert(active, loaded);
            }
            Err(_) if waiting.contains(&plugin.id) => {}
            Err(unloaded) => {
                let mut recovery =
                    prepare(deps, plugin.id, candidates(state, &plugin, None)?).await?;
                if let (Unloaded::Failed(failure), Some(code)) = (unloaded, active.generation()) {
                    recovery.failed.push((code, failure));
                }
                let mut restored = plugin;
                restored.active = recovery.target.as_ref().map(|(reference, _)| *reference);
                restored.rollback_target = None;
                let change = ActivationWrite {
                    plugins: vec![restored],
                    failed: std::mem::take(&mut recovery.failed),
                    ..ActivationWrite::default()
                };
                commit(deps, state, &change).await?;
                state.loaded.extend(recovery.loaded());
                moved = true;
            }
        }
    }
    Ok(moved)
}

impl Registry {
    /// Restore what this node ran before its newest follow that is still in effect.
    ///
    /// The node first tries to catch up. A registration it has yet to follow through would
    /// otherwise be followed at the next occasion, over what the rollback restored; followed
    /// now, it is the newest follow, the one the owner means. One the node cannot follow
    /// through stays unfollowed, and says why in the status.
    ///
    /// A follow that passed several registrations is undone as a whole: the node ran none of
    /// them by itself. The registered intent is unchanged.
    pub async fn rollback(&self) -> Result<Rollback, RegistryError> {
        if let Err(error) = self.catch_up(&CancellationToken::new()).await {
            tracing::debug!(%error, "this node rolls back while behind the latest registration");
        }
        let RollbackPlan {
            expected,
            undone,
            mut change,
            recoveries,
        } = rollback_plan(&*self.read().await?)?;
        let mut loaded = BTreeMap::new();
        for (id, candidates) in recoveries {
            let mut recovery = prepare(&self.deps, id, candidates).await?;
            if let Some(plugin) = change.plugins.iter_mut().find(|plugin| plugin.id == id) {
                plugin.active = recovery.target.as_ref().map(|(reference, _)| *reference);
                plugin.rollback_target = None;
            }
            change.failed.append(&mut recovery.failed);
            loaded.extend(recovery.loaded());
        }
        let mut state = self.state.lock().await;
        // A registration accepted meanwhile changes nothing a rollback reads.
        if !expected.references_stand(&state) {
            return Err(RegistryError::Conflict("rollback".into()));
        }
        // The configuration it restores must be one this host interprets, which is settled
        // before anything is written.
        if let Some(id) = change.configuration {
            let record = state.intent.configurations.get(&id).ok_or_else(|| {
                RegistryError::Intent(format!("registration {id} has no configuration"))
            })?;
            configuration::activate(&self.deps, record)?;
        }
        commit(&self.deps, &mut state, &change).await?;
        state.loaded.extend(loaded);
        self.settle(&mut state).await?;
        let warnings = cleanup_artifacts(&self.deps, &state)
            .await
            .into_iter()
            .collect();
        Ok(Rollback {
            since: undone.after,
            registration: undone.through,
            // As they stand once the node has settled: aligning may have moved one further.
            plugins: change
                .plugins
                .iter()
                .map(|plugin| state.reference(plugin.id))
                .collect(),
            configuration: change.configuration,
            warnings,
        })
    }
}

struct RollbackPlan {
    expected: registration::Expected,
    undone: Follow,
    change: ActivationWrite,
    recoveries: BTreeMap<PluginId, Vec<Candidate>>,
}

/// What this node ran before its newest follow that is still in effect, from its own record.
///
/// The node's first follow is not one: nothing ran before it.
fn rollback_plan(state: &State) -> Result<RollbackPlan, RegistryError> {
    let follows = state.node.replaced.iter();
    let (undone, replaced) = follows
        .clone()
        .zip(follows.skip(1))
        .rev()
        .map(|((after, _), (through, replaced))| {
            let follow = Follow {
                after: *after,
                through: *through,
            };
            (follow, replaced)
        })
        .find(|(follow, _)| effective(state, follow))
        .ok_or(RegistryError::NoRollbackTarget)?;
    let mut change = ActivationWrite::default();
    if undone.wrote(state.node.configuration) {
        change.configuration = replaced.configuration;
    }
    let mut recoveries = BTreeMap::new();
    for plugin in state.node.plugins.values() {
        let code = plugin
            .active
            .is_some_and(|active| undone.wrote(active.registration()));
        let name = state.name_stands(undone.through, plugin);
        if !code && !name {
            continue;
        }
        let mut restored = plugin.clone();
        if name {
            restored.named_by = replaced.names.get(&plugin.id).copied().flatten();
        }
        let added = name && restored.named_by.is_none();
        // The name the follow left it with is none: a registration it passed removed the plugin.
        let removed = name
            && state
                .name_at(plugin.id, plugin.named_by)
                .is_some_and(|row| row.name.is_none());
        if added {
            restored.active = None;
            restored.rollback_target = None;
        } else if code || removed {
            recoveries.insert(plugin.id, candidates(state, plugin, Some(&undone))?);
        }
        change.plugins.push(restored);
    }
    Ok(RollbackPlan {
        expected: registration::Expected::capture(state),
        undone,
        change,
        recoveries,
    })
}

/// Whether this node still runs by something `follow` wrote.
fn effective(state: &State, follow: &Follow) -> bool {
    follow.wrote(state.node.configuration)
        || state.node.plugins.values().any(|plugin| {
            state.name_stands(follow.through, plugin)
                || plugin
                    .active
                    .is_some_and(|active| follow.wrote(active.registration()))
        })
}
