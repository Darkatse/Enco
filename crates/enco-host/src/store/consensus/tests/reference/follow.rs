//! What the reference node writes when it follows a registration.
use super::*;
use enco_kernel::FollowWrite;

impl Run {
    /// The references of a node that runs whatever each registration names: enough to hold a
    /// reference to every kind of row a snapshot replaces under it.
    pub(super) fn follow(&mut self, registration: &Registration) -> FollowWrite {
        let record = registration.record();
        let mut replaced = Replaced::default();
        let mut plugins = BTreeMap::new();
        for plugin in record.names.keys().chain(record.code.keys()) {
            let reference = self.references.entry(*plugin).or_insert(PluginRecord {
                id: *plugin,
                named_by: None,
                active: None,
                rollback_target: None,
            });
            if record.names.contains_key(plugin) {
                let previous = reference.named_by.replace(record.id);
                replaced.names.insert(*plugin, previous);
            }
            if let Some(code) = record.code.get(plugin) {
                let named = registration
                    .generations()
                    .iter()
                    .find(|generation| generation.id.plugin == *plugin)
                    .and_then(GenerationRecord::artifact);
                // The node's host ships the same factory code for every plugin.
                let factory = ContentHash::of(b"factory code");
                reference.rollback_target = reference.active;
                reference.active = Some(match (code, named) {
                    (RegisteredCode::Generation, Some(_)) => PluginActivation::Generation {
                        registration: record.id,
                        factory: None,
                    },
                    (RegisteredCode::Generation, None) => PluginActivation::Generation {
                        registration: record.id,
                        factory: Some(factory),
                    },
                    (RegisteredCode::Factory, _) => PluginActivation::Factory {
                        artifact: factory,
                        registration: Some(record.id),
                    },
                });
            }
            plugins.insert(*plugin, reference.clone());
        }
        let configuration = registration.configuration().is_some();
        if configuration {
            replaced.configuration = self.configuration.replace(record.id);
        }
        let trials: Vec<_> = plugins
            .values()
            .filter_map(|plugin| plugin.active?.code().generation(plugin.id))
            .filter(|trial| trial.id.registration == record.id)
            .collect();
        self.health
            .extend(trials.iter().map(|trial| (*trial, Health::Trial)));
        self.replaced.insert(record.id, replaced.clone());
        FollowWrite {
            registration: record.id,
            plugins: plugins.into_values().collect(),
            trials,
            configuration,
            replaced,
        }
    }
}
