//! Following: this node's references move to what the registrations through one of them
//! leave registered.
//!
//! A follow starts from what the node runs and passes every registration of a history after the
//! last one it followed through. Here is what that moves; `target` admits it before it is
//! written.
use super::moves::Moves;
use super::*;
use std::collections::BTreeSet;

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
    /// Rollback targets are left alone: they are judged when the follow is written. Whether a
    /// name changed is judged once every registration is passed: only the first and the last
    /// name tell.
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

    /// What this node moves when it follows `history` through `through`.
    ///
    /// `through` is a registration of `history` the node has not followed through: the latest
    /// accepted one, or one this node offers after it.
    ///
    /// Each registration is passed by the same rule, in order, and only the outcome counts: a
    /// registration passed on the way leaves no trace of its own. Fails when the outcome follows
    /// the host for a plugin this host ships no factory code for.
    ///
    /// A reference gives its plugin the name of the row it points at, so two rows may give one
    /// name, and no row gives what a row that removes the name gives: none. A plugin whose
    /// name is in the end what it was keeps the row it pointed at, whatever rows were passed.
    pub fn moves(
        &self,
        history: &History,
        through: RegistrationId,
    ) -> Result<Moves, RegistryError> {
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
        let mut plugins = passing.plugins;
        plugins.retain(|id, plugin| {
            let runs = self.reference(*id);
            if history.name_here(plugin) == history.name_here(&runs) {
                plugin.named_by = runs.named_by;
            }
            *plugin != runs
        });
        let configuration = passing.configuration;
        Ok(Moves {
            plugins,
            configuration: configuration.filter(|_| configuration != self.node.configuration),
        })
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
}
