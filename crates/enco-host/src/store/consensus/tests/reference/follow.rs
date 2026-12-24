//! What the reference node writes when it follows through accepted registrations.
use super::*;
use enco_kernel::{FollowWrite, ReferenceWrite};

/// The name the registration `by` gives `plugin`; none when it gives none, or removes the plugin.
fn name(model: &Model, plugin: PluginId, by: Option<RegistrationId>) -> Option<PluginName> {
    let mut registrations = model.control.registrations().iter();
    let registration = registrations.find(|registration| Some(registration.id) == by)?;
    registration.plugins.get(&plugin)?.name()?.cloned()
}

impl Run {
    /// One follow of a node that runs whatever the registrations name, through the last of
    /// `registrations`: enough to hold a reference to every kind of row a snapshot replaces
    /// under it, and to pass several registrations in one write.
    pub(super) fn follow(&mut self, registrations: &[Registration]) -> FollowWrite {
        let before = self.references.clone();
        let ran = self.configuration;
        for registration in registrations {
            self.pass(registration);
        }
        // A reference whose name is in the end what it was keeps the row it pointed at.
        for (id, reference) in &mut self.references {
            let named_by = before.get(id).and_then(|earlier| earlier.named_by);
            if name(&self.model, *id, reference.named_by) == name(&self.model, *id, named_by) {
                reference.named_by = named_by;
            }
        }
        let mut replaced = Replaced::default();
        let mut trials = Vec::new();
        let mut plugins = Vec::new();
        for (id, reference) in &self.references {
            let earlier = before.get(id);
            if earlier == Some(reference) {
                continue;
            }
            let named_by = earlier.and_then(|earlier| earlier.named_by);
            if reference.named_by != named_by {
                replaced.names.insert(*id, named_by);
            }
            if reference.active != earlier.and_then(|earlier| earlier.active) {
                trials.extend(
                    reference
                        .active
                        .and_then(|active| active.code().generation(*id)),
                );
            }
            plugins.push(reference.clone());
        }
        let configuration = self.configuration.filter(|_| self.configuration != ran);
        if configuration.is_some() {
            replaced.configuration = ran;
        }
        let through = registrations.last().unwrap().id;
        self.health
            .extend(trials.iter().map(|trial| (*trial, Health::Trial)));
        self.replaced.insert(through, replaced.clone());
        FollowWrite {
            through,
            references: ReferenceWrite {
                plugins,
                trials,
                configuration,
            },
            replaced,
        }
    }

    /// Make the node's references what `registration` names.
    ///
    /// The store holds any reference to a registration that gave the plugin something to run, so
    /// each way of giving it stands for one kind of reference.
    fn pass(&mut self, registration: &Registration) {
        // The node's host ships the same factory code for every plugin.
        let factory = ContentHash::of(b"factory code");
        for (plugin, change) in &registration.plugins {
            let reference = self.references.entry(*plugin).or_insert(PluginRecord {
                id: *plugin,
                named_by: None,
                active: None,
                rollback_target: None,
            });
            if change.name().is_some() {
                reference.named_by = Some(registration.id);
            }
            if change.settings().is_some() {
                reference.rollback_target = reference.active;
                reference.active = Some(match change.code() {
                    Some(CodeChoice::Directory { .. }) => PluginActivation::Generation {
                        registration: registration.id,
                        factory: None,
                    },
                    Some(CodeChoice::Factory) => PluginActivation::Factory {
                        artifact: factory,
                        registration: Some(registration.id),
                    },
                    None => PluginActivation::Generation {
                        registration: registration.id,
                        factory: Some(factory),
                    },
                });
            }
        }
        if registration.configuration.is_some() {
            self.configuration = Some(registration.id);
        }
    }
}
