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
            RegistryError::Intent(format!(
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
    /// Which registration last changed each Space unit path in the home through `at`.
    ///
    /// A settings-only generation changes `config.toml`, not `plugins/<name>`; removing or
    /// renaming a plugin or removing an instructions file still attributes the change to its path.
    pub(super) fn changed_by(
        &self,
        at: Option<RegistrationId>,
    ) -> Result<BTreeMap<IntentPath, ChangedBy<NodeId>>, RegistryError> {
        let mut changed = BTreeMap::new();
        let mut active_names: BTreeMap<PluginId, PluginName> = BTreeMap::new();
        for (id, record) in self.registrations_through(at) {
            let by = ChangedBy {
                registration: *id,
                node: record.node,
                initiator: record.initiator.clone(),
            };
            if self.intent.configurations.contains_key(id) {
                changed.insert(IntentPath::Configuration, by.clone());
            }
            if let Some(instructions) = self.intent.instructions.get(id) {
                for file in instructions.keys() {
                    changed.insert(IntentPath::Instructions(file.clone()), by.clone());
                }
            }
            for (plugin_id, row) in &record.names {
                if let Some(old) = active_names.remove(plugin_id) {
                    changed.insert(IntentPath::Plugin(old), by.clone());
                }
                if let Some(new) = &row.name {
                    active_names.insert(*plugin_id, new.clone());
                    changed.insert(IntentPath::Plugin(new.clone()), by.clone());
                }
            }
            for (plugin_id, registered) in &record.code {
                let brought = match registered {
                    RegisteredCode::Generation => Some(self.generation(GenerationId {
                        registration: *id,
                        plugin: *plugin_id,
                    })?),
                    RegisteredCode::Factory => None,
                };
                if RegisteredSource::chosen(*id, brought).is_some() {
                    let name = active_names.get(plugin_id).cloned().ok_or_else(|| {
                        RegistryError::Intent(format!(
                            "registration {id} selects code for unnamed identity {plugin_id}"
                        ))
                    })?;
                    changed.insert(IntentPath::Plugin(name), by.clone());
                }
            }
        }
        Ok(changed)
    }
}
