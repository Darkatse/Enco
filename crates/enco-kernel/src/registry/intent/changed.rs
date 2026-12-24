//! Which accepted Space registration last changed each Space unit path in the home.
use super::*;

/// Which accepted Space registration last changed one unit in the home, and who offered it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct ChangedBy<N = NodeName> {
    /// The registration that made the change.
    pub registration: RegistrationId,
    /// The member that offered the registration.
    pub node: N,
    /// Who initiated the registration and why.
    pub initiator: Initiator,
}

impl ChangedBy<NodeId> {
    /// This provenance with its offering node named as `names` name it.
    pub(super) fn named(
        self,
        names: &BTreeMap<NodeId, NodeName>,
    ) -> Result<ChangedBy, RegistryError> {
        let node = names.get(&self.node).cloned().ok_or_else(|| {
            RegistryFault::Inconsistent(format!(
                "registration {} was offered by node {}, which the Space has no record of",
                self.registration, self.node
            ))
        })?;
        Ok(ChangedBy {
            registration: self.registration,
            node,
            initiator: self.initiator,
        })
    }
}

impl State {
    /// Which registration last changed each Space unit path in the home, at `at`.
    ///
    /// New settings change `config.toml`, not `plugins/<name>`. Renaming a plugin changes both
    /// its paths, and removing a unit changes the path it had.
    pub(super) fn changed_by(
        &self,
        at: Option<RegistrationId>,
    ) -> BTreeMap<IntentPath, ChangedBy<NodeId>> {
        let mut changed = BTreeMap::new();
        let mut names: BTreeMap<PluginId, &PluginName> = BTreeMap::new();
        for registration in self.history.through(at) {
            let mut paths = Vec::new();
            if registration.configuration.is_some() {
                paths.push(IntentPath::Configuration);
            }
            let instructions = registration.instructions.keys().cloned();
            paths.extend(instructions.map(IntentPath::Instructions));
            for (plugin, change) in &registration.plugins {
                let before = names.get(plugin).copied();
                match change.name() {
                    Some(Some(name)) => {
                        names.insert(*plugin, name);
                    }
                    Some(None) => {
                        names.remove(plugin);
                    }
                    None => {}
                }
                if !matches!(change, PluginChange::Settings { .. }) {
                    let after = names.get(plugin).copied();
                    let directories = before.into_iter().chain(after).cloned();
                    paths.extend(directories.map(IntentPath::Plugin));
                }
            }
            let by = ChangedBy {
                registration: registration.id,
                node: registration.node,
                initiator: registration.initiator.clone(),
            };
            changed.extend(paths.into_iter().map(|path| (path, by.clone())));
        }
        changed
    }
}
