//! Following: this node's references move to what the registrations through one of them
//! leave registered.
//!
//! A follow starts from what the node runs and ends on a target: the references it would have
//! once it followed every registration of a history, the one it offers included when it offers
//! one. Here is what a target is and what moving to it writes; `catch_up` puts one together and
//! admits it first.
use super::registration::Expected;
use super::*;
use crate::{FollowWrite, Replaced};
use std::collections::BTreeSet;

/// A target put together on this node: where a follow would take it, with the code it would
/// then run.
///
/// It is admitted, and then written, only while the node is as the target was read from.
#[derive(Clone)]
pub(super) struct Target {
    /// What the target was read from.
    pub expected: Expected,
    /// The write that takes the node to the target.
    pub write: FollowWrite,
    /// The code the target runs that the state does not hold, loaded for it.
    pub loaded: BTreeMap<CodeRef, Loaded>,
}

/// This node's references while a follow passes registrations, from what the node runs.
struct Passing {
    plugins: BTreeMap<PluginId, PluginRecord>,
    configuration: Option<RegistrationId>,
    /// The plugins that follow the host by a registration passed, where this host ships no
    /// factory code for them.
    unshipped: BTreeSet<PluginId>,
}

impl State {
    /// What following `registration` makes of `passing`, this node's references once it
    /// followed every registration of `history` before it.
    ///
    /// A plugin takes the name the registration wrote for it. A plugin it only gave code keeps
    /// the name it runs under here; one that does not run here takes its registered name. A
    /// plugin it gives this host's factory code where this host ships none is left as it was
    /// and noted, until a later registration gives it code that resolves here or removes it.
    /// Rollback targets are left alone: they are judged when the follow is written. So is
    /// whether a name changed, which only the first and the last name tell.
    fn pass(&self, history: &History, passing: &mut Passing, registration: &Registration) {
        let at = Some(registration.id);
        for (id, change) in &registration.plugins {
            let plugin = passing
                .plugins
                .entry(*id)
                .or_insert_with(|| self.reference(*id));
            if change.name().is_some() {
                plugin.named_by = at;
            }
            if matches!(change, PluginChange::Removed) {
                plugin.active = None;
                passing.unshipped.remove(id);
            }
            if change.settings().is_none() {
                continue;
            }
            let selection = history.selected(*id, at);
            match selection.and_then(|selection| self.resolve(*id, &selection)) {
                Some(active) => {
                    if plugin.active.is_none() {
                        plugin.named_by = history.named_by(*id, at);
                    }
                    plugin.active = Some(active);
                    passing.unshipped.remove(id);
                }
                None => {
                    passing.unshipped.insert(*id);
                }
            }
        }
        if registration.configuration.is_some() {
            passing.configuration = at;
        }
    }

    /// The follow that takes this node through `through`, as it would be written.
    ///
    /// `through` is a registration of `history` the node has not followed through: the latest
    /// accepted one, or one this node offers after it.
    ///
    /// Each registration is passed by the same rule, in order, and only the outcome is
    /// written: the final references, what they replaced, and the generations the node then
    /// runs for the first time. A registration passed on the way leaves no trace of its own.
    /// Fails when the outcome follows the host for a plugin this host ships no factory code
    /// for.
    ///
    /// A reference gives its plugin the name of the row it points at, so two rows may give one
    /// name, and no row gives what a row that removes the name gives: none. A plugin whose
    /// name is in the end what it was keeps the row it pointed at. The follow then replaced
    /// no name of it, whatever rows it passed.
    pub fn follow(
        &self,
        history: &History,
        through: RegistrationId,
    ) -> Result<FollowWrite, RegistryError> {
        let mut passing = Passing {
            plugins: self.node.plugins.clone(),
            configuration: self.node.configuration,
            unshipped: BTreeSet::new(),
        };
        let followed = self.followed_through();
        let unfollowed = history.through(Some(through));
        for registration in unfollowed.filter(|passed| Some(passed.id) > followed) {
            self.pass(history, &mut passing, registration);
        }
        let mut unshipped = passing.unshipped.into_iter();
        if let Some(name) = unshipped.find_map(|plugin| history.name(plugin, Some(through))) {
            return Err(RegistryError::FactoryNotShipped(name.clone()));
        }
        let configuration = passing.configuration;
        let mut write = FollowWrite {
            through,
            plugins: Vec::new(),
            trials: Vec::new(),
            configuration: configuration.filter(|_| configuration != self.node.configuration),
            replaced: Replaced::default(),
        };
        if write.configuration.is_some() {
            write.replaced.configuration = self.node.configuration;
        }
        for (id, mut plugin) in passing.plugins {
            let runs = self.reference(id);
            if history.name_here(&plugin) == history.name_here(&runs) {
                plugin.named_by = runs.named_by;
            }
            if plugin == runs {
                continue;
            }
            if plugin.named_by != runs.named_by {
                write.replaced.names.insert(id, runs.named_by);
            }
            if plugin.active != runs.active {
                let generation = plugin
                    .active
                    .and_then(|active| active.code().generation(id));
                write.trials.extend(generation);
            }
            write.plugins.push(plugin);
        }
        Ok(write)
    }

    /// Give each plugin whose code `write` replaces its rollback target: the code it runs now,
    /// when that may serve as one, as its health stands at this moment.
    ///
    /// Only what this node ran can be a target, whatever registrations the follow passed.
    fn retire(&self, write: &mut FollowWrite) {
        for plugin in &mut write.plugins {
            let runs = self.reference(plugin.id);
            if plugin.active != runs.active {
                plugin.rollback_target = self.next_rollback(&runs);
            }
        }
    }

    /// The reference this node writes when it follows the registration that left `selection` to
    /// `plugin`.
    ///
    /// It runs the bytes of the source directory, or this host's factory code, with the
    /// settings. Factory code with empty settings runs as itself. None when the code follows
    /// the host and this host ships no factory code for the plugin.
    pub fn resolve(&self, plugin: PluginId, selection: &Selection) -> Option<PluginActivation> {
        let registration = selection.registration;
        Some(match selection.source {
            CodeSource::Directory { .. } => PluginActivation::Generation {
                registration,
                factory: None,
            },
            CodeSource::Factory => {
                let artifact = *self.factory.get(&plugin)?;
                if selection.settings == PluginSettings::default() {
                    PluginActivation::Factory {
                        artifact,
                        registration: Some(registration),
                    }
                } else {
                    PluginActivation::Generation {
                        registration,
                        factory: Some(artifact),
                    }
                }
            }
        })
    }

    /// Whether the follow through `through` moved the name of `plugin` here and the plugin
    /// still has it.
    ///
    /// The owner's rollback of the follow then restores the name it replaced.
    pub fn name_stands(&self, through: RegistrationId, plugin: &PluginRecord) -> bool {
        let moved = self
            .node
            .replaced
            .get(&through)
            .is_some_and(|replaced| replaced.names.contains_key(&plugin.id));
        // A follow moves a name to the one registered as of the registration it goes through.
        moved && plugin.named_by == self.history.named_by(plugin.id, Some(through))
    }

    /// This node's references for a plugin; one it has never seen has none.
    pub fn reference(&self, id: PluginId) -> PluginRecord {
        self.node.plugins.get(&id).cloned().unwrap_or(PluginRecord {
            id,
            named_by: None,
            active: None,
            rollback_target: None,
        })
    }

    /// The code being replaced becomes the rollback target only when it may serve as one:
    /// factory code always, a generation once healthy on this node.
    pub fn next_rollback(&self, plugin: &PluginRecord) -> Option<PluginActivation> {
        let serves = |active: PluginActivation| match active.code().generation(plugin.id) {
            None => true,
            Some(code) => self.node.health.get(&code) == Some(&Health::Healthy),
        };
        match plugin.active {
            Some(active) if serves(active) => Some(active),
            _ => plugin.rollback_target,
        }
    }
}

/// Write `target`, admitted on `state` as it is, and take in the code loaded for it.
///
/// The code it replaces becomes the rollback target here, as its health stands now. The caller
/// settles the references and publishes what the node then runs.
pub(super) async fn write(
    deps: &RegistryDeps,
    state: &mut State,
    target: Target,
) -> Result<(), RegistryError> {
    let Target {
        mut write, loaded, ..
    } = target;
    state.retire(&mut write);
    factory::retain(deps, &write.plugins).await?;
    deps.store.follow(&write).await?;
    state.followed(write);
    state.loaded.extend(loaded);
    Ok(())
}
