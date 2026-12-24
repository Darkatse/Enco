//! The owner's rollback: this node returns to what it ran before one of its follows.
//!
//! It reads this node's own record and leaves the registered intent as it is.
use super::recovery::{Fallback, fallbacks, recover};
use super::references::{self, Change};
use super::target::Expected;
use super::*;

/// The follow a rollback undoes: the registrations after `after` through `through`.
struct Undone {
    /// The registration the node had followed through before it.
    after: RegistrationId,
    /// The registration it followed through.
    through: RegistrationId,
}

impl Undone {
    /// Whether the follow wrote a reference that names `registration`.
    fn wrote(&self, registration: Option<RegistrationId>) -> bool {
        registration.is_some_and(|id| self.after < id && id <= self.through)
    }

    /// Whether this node still runs by something the follow wrote.
    fn in_effect(&self, state: &State) -> bool {
        self.wrote(state.node.configuration)
            || state.node.plugins.values().any(|plugin| {
                state.name_stands(self.through, plugin)
                    || plugin
                        .active
                        .is_some_and(|active| self.wrote(active.registration()))
            })
    }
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
            configuration,
            plugins,
        } = plan(&*self.read().await?)?;
        let restored: Vec<_> = plugins.iter().map(|(plugin, _)| plugin.id).collect();
        let mut change = Change::default();
        change.write.references.configuration = configuration;
        for (plugin, fallbacks) in plugins {
            match fallbacks {
                Some(fallbacks) => {
                    let recovery = recover(&self.deps, plugin.id, fallbacks).await?;
                    change.recover(plugin, recovery);
                }
                None => change.write.references.plugins.push(plugin),
            }
        }
        let mut state = self.state.lock().await;
        // A registration accepted meanwhile changes nothing a rollback reads.
        if !expected.references_stand(&state) {
            return Err(RegistryError::Conflict("rollback".into()));
        }
        // The configuration it restores must be one this host interprets, which is settled
        // before anything is written.
        if let Some(restored) = state.history.configuration(configuration) {
            ActiveConfig::readable(&self.deps, restored)?;
        }
        references::activate(&self.deps, &mut state, change).await?;
        self.settle(&mut state).await?;
        let warnings = cleanup_artifacts(&self.deps, &state).await;
        Ok(Rollback {
            since: undone.after,
            registration: undone.through,
            // As they stand once the node has settled: aligning may have moved one further.
            plugins: restored.into_iter().map(|id| state.reference(id)).collect(),
            configuration,
            warnings: warnings.into_iter().collect(),
        })
    }
}

struct RollbackPlan {
    expected: Expected,
    undone: Undone,
    /// The configuration it restores, when the follow changed it.
    configuration: Option<RegistrationId>,
    /// The plugins it restores under the names they had, each with what its code may go back to
    /// when the follow changed that.
    plugins: Vec<(PluginRecord, Option<Vec<Fallback>>)>,
}

/// What this node ran before its newest follow that is still in effect, from its own record.
///
/// The node's first follow is not one: nothing ran before it.
fn plan(state: &State) -> Result<RollbackPlan, RegistryError> {
    let follows = state.node.replaced.iter();
    let (undone, replaced) = follows
        .clone()
        .zip(follows.skip(1))
        .rev()
        .map(|((after, _), (through, replaced))| {
            let undone = Undone {
                after: *after,
                through: *through,
            };
            (undone, replaced)
        })
        .find(|(undone, _)| undone.in_effect(state))
        .ok_or(RegistryError::NoRollbackTarget)?;
    let mut plugins = Vec::new();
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
        let removed =
            name && plugin.named_by.is_some() && state.history.name_here(plugin).is_none();
        let mut goes_back = None;
        if added {
            restored.active = None;
            restored.rollback_target = None;
        } else if code || removed {
            let mut fallbacks = fallbacks(state, plugin)?;
            // It never lands on settings the follow brought, on another host's factory code.
            fallbacks.retain(|fallback| !undone.wrote(fallback.reference.registration()));
            goes_back = Some(fallbacks);
        }
        plugins.push((restored, goes_back));
    }
    Ok(RollbackPlan {
        expected: Expected::capture(state),
        configuration: replaced
            .configuration
            .filter(|_| undone.wrote(state.node.configuration)),
        undone,
        plugins,
    })
}
