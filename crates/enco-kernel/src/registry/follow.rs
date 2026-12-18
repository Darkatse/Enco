//! Following: this node's references move to what the registrations through one of them
//! leave registered.
//!
//! A follow starts from what the node runs and ends on a target: the references it would have
//! once it followed every accepted registration, the one it offers included when it offers one.
//! Here is what a target is and what moving to it writes; `catch_up` puts one together and
//! admits it first.
use super::registration::Expected;
use super::*;
use crate::{FollowWrite, Replaced};
use std::ops::Bound;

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
    /// The plugins a registration passed gave this host's factory code, where this host ships
    /// none, by the name they then have.
    unshipped: BTreeMap<PluginId, PluginName>,
}

impl State {
    /// The accepted registrations this node has not followed through, in order.
    pub fn unfollowed(&self) -> impl DoubleEndedIterator<Item = &RegistrationRecord> {
        let after = self
            .followed_through()
            .map_or(Bound::Unbounded, Bound::Excluded);
        self.intent
            .registrations
            .range((after, Bound::Unbounded))
            .map(|(_, record)| record)
    }

    /// What following the registration `record` makes of `passing`, this node's references
    /// once it followed every registration before it.
    ///
    /// `brought` gives the generation it brought for a plugin, and `configuration` says whether
    /// it brought a configuration.
    ///
    /// A plugin takes the name the registration wrote for it. A plugin it only gave code keeps
    /// the name it runs under here; one that does not run here takes its registered name. A
    /// plugin it gives this host's factory code where this host ships none is left as it was
    /// and noted, until a later registration gives it code that resolves here or removes it.
    /// Rollback targets are left alone: they are judged when the follow is written. So is
    /// whether a name changed, which only the first and the last name tell.
    fn pass<'a>(
        &self,
        passing: &mut Passing,
        record: &RegistrationRecord,
        brought: impl Fn(PluginId) -> Option<&'a GenerationRecord>,
        configuration: bool,
    ) -> Result<(), RegistryError> {
        // Numbers are consecutive from one, so this bounds what was registered before it.
        let before = Some(RegistrationId(record.id.0 - 1));
        for (id, name) in &record.names {
            let plugin = passing
                .plugins
                .entry(*id)
                .or_insert_with(|| self.reference(*id));
            plugin.named_by = Some(record.id);
            if name.name.is_none() {
                plugin.active = None;
                passing.unshipped.remove(id);
            }
        }
        for (id, code) in &record.code {
            let Some(active) = self.resolve(*id, record.id, *code, brought(*id)) else {
                let name = self.name_given(record, *id, before)?;
                passing.unshipped.insert(*id, name);
                continue;
            };
            passing.unshipped.remove(id);
            let plugin = passing
                .plugins
                .entry(*id)
                .or_insert_with(|| self.reference(*id));
            if plugin.active.is_none() && !record.names.contains_key(id) {
                plugin.named_by = self.registered_name(*id, before).map(|(by, _)| by);
            }
            plugin.active = Some(active);
        }
        if configuration {
            passing.configuration = Some(record.id);
        }
        Ok(())
    }

    /// This node's references once it followed every accepted registration, with the last of
    /// them; none when it has followed through the latest.
    fn pass_unfollowed(&self) -> Result<(Passing, Option<RegistrationId>), RegistryError> {
        let mut passing = Passing {
            plugins: self.node.plugins.clone(),
            configuration: self.node.configuration,
            unshipped: BTreeMap::new(),
        };
        let mut through = None;
        for record in self.unfollowed() {
            let registration = record.id;
            let brought = |plugin| {
                let generation = GenerationId {
                    registration,
                    plugin,
                };
                self.intent.generations.get(&generation)
            };
            let configuration = self.intent.configurations.contains_key(&registration);
            self.pass(&mut passing, record, brought, configuration)?;
            through = Some(registration);
        }
        Ok((passing, through))
    }

    /// The follow that takes this node from what it runs through the latest accepted
    /// registration, as it would be written; none when the node has followed through it.
    ///
    /// Each registration is passed by the same rule, in order, and only the outcome is
    /// written: the final references, what they replaced, and the generations the node then
    /// runs for the first time. A registration passed on the way leaves no trace of its own.
    /// Fails when the outcome follows the host for a plugin this host ships no factory code
    /// for.
    pub fn follow_latest(&self) -> Result<Option<FollowWrite>, RegistryError> {
        let (passing, through) = self.pass_unfollowed()?;
        through
            .map(|through| self.outcome(passing, through, None))
            .transpose()
    }

    /// The follow that takes this node through `offered`, a registration it offers, past the
    /// accepted registrations it has not followed through.
    ///
    /// It is [`State::follow_latest`] with one more registration passed at the end.
    pub fn follow_offered(&self, offered: &Registration) -> Result<FollowWrite, RegistryError> {
        let (mut passing, _) = self.pass_unfollowed()?;
        let brought = |plugin| {
            let generations = offered.generations().iter();
            generations
                .into_iter()
                .find(|generation| generation.id.plugin == plugin)
        };
        let configuration = offered.configuration().is_some();
        self.pass(&mut passing, offered.record(), brought, configuration)?;
        self.outcome(passing, offered.id(), Some(offered.record()))
    }

    /// The write that leaves this node with the references `passing` ends on, having followed
    /// through `through`.
    ///
    /// `offered` is the registration this node offers at the end, when it offers one.
    ///
    /// A reference gives its plugin the name of the row it points at, so two rows may give one
    /// name, and no row gives what a row that removes the name gives: none. A plugin whose
    /// name is in the end what it was keeps the row it pointed at. The follow then replaced
    /// no name of it, whatever rows it passed.
    fn outcome(
        &self,
        passing: Passing,
        through: RegistrationId,
        offered: Option<&RegistrationRecord>,
    ) -> Result<FollowWrite, RegistryError> {
        if let Some(name) = passing.unshipped.into_values().next() {
            return Err(RegistryError::FactoryNotShipped(name));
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
            if self.name_by(&plugin, offered) == self.name_by(&runs, offered) {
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

    /// The reference a registration that gave `plugin` code writes on this node.
    ///
    /// It runs the bytes the generation names, or this host's factory code, with the
    /// generation's settings or as itself.
    ///
    /// `brought` is the generation the registration brought for the plugin, absent when it gave
    /// factory code run as itself. The result is absent when the code follows the host and this
    /// host ships no factory code for the plugin.
    pub fn resolve(
        &self,
        plugin: PluginId,
        registration: RegistrationId,
        code: RegisteredCode,
        brought: Option<&GenerationRecord>,
    ) -> Option<PluginActivation> {
        let named = brought.and_then(GenerationRecord::artifact);
        Some(match (code, named) {
            (RegisteredCode::Generation, Some(_)) => PluginActivation::Generation {
                registration,
                factory: None,
            },
            (RegisteredCode::Generation, None) => PluginActivation::Generation {
                registration,
                factory: Some(*self.factory.get(&plugin)?),
            },
            (RegisteredCode::Factory, _) => PluginActivation::Factory {
                artifact: *self.factory.get(&plugin)?,
                registration: Some(registration),
            },
        })
    }

    /// The name a registration gives `plugin`, or the one registered as of `before` it.
    fn name_given(
        &self,
        record: &RegistrationRecord,
        plugin: PluginId,
        before: Option<RegistrationId>,
    ) -> Result<PluginName, RegistryError> {
        record
            .names
            .get(&plugin)
            .map_or_else(
                || self.registered_name(plugin, before).map(|(_, row)| row),
                Some,
            )
            .and_then(|row| row.name.clone())
            .ok_or_else(|| {
                RegistryError::Intent(format!(
                    "registration {} gives code to unnamed identity {plugin}",
                    record.id
                ))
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
        let registered = self
            .registered_name(plugin.id, Some(through))
            .map(|(by, _)| by);
        moved && plugin.named_by == registered
    }

    /// The name `plugin` has by the reference it holds; none for a plugin without one.
    ///
    /// `offered` is a registration not accepted yet, which the reference may name.
    pub fn name_by<'a>(
        &'a self,
        plugin: &PluginRecord,
        offered: Option<&'a RegistrationRecord>,
    ) -> Option<&'a PluginName> {
        let by = plugin.named_by?;
        let row = match offered {
            Some(record) if record.id == by => record.names.get(&plugin.id),
            _ => self.name_at(plugin.id, Some(by)),
        };
        row?.name.as_ref()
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
