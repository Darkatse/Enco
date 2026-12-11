//! Following a registration: this node's references move to what the control plane accepted.
//!
//! What a node writes is a function of what runs on it and of the registration, so the node that
//! offered a registration and a node that finds it later write by the same rule.
use super::*;
use crate::{FollowWrite, Replaced};

impl State {
    /// What following `registration`, the one after the last this node followed, writes here.
    ///
    /// A plugin takes the name the registration wrote for it. A plugin it only gave code keeps
    /// the name it runs under here; one that does not run here takes its registered name. Fails
    /// when it gives a plugin this host's factory code and this host ships none.
    pub fn follow(&self, registration: &Registration) -> Result<FollowWrite, RegistryError> {
        let record = registration.record();
        let mut replaced = Replaced::default();
        let mut plugins: BTreeMap<PluginId, PluginRecord> = BTreeMap::new();
        for (id, name) in &record.names {
            let plugin = plugins.entry(*id).or_insert_with(|| self.reference(*id));
            replaced
                .names
                .insert(*id, plugin.named_by.replace(record.id));
            if name.name.is_none() {
                plugin.rollback_target = self.next_rollback(plugin);
                plugin.active = None;
            }
        }
        let mut trials = Vec::new();
        for (id, code) in &record.code {
            let brought = registration
                .generations()
                .iter()
                .find(|generation| generation.id.plugin == *id);
            let Some(active) = self.resolve(*id, record.id, *code, brought) else {
                return Err(RegistryError::FactoryNotShipped(
                    self.name_given(record, *id)?,
                ));
            };
            trials.extend(active.code().generation(*id));
            let plugin = plugins.entry(*id).or_insert_with(|| self.reference(*id));
            if plugin.active.is_none() && !record.names.contains_key(id) {
                let registered = self.registered_name(*id, None).map(|(by, _)| by);
                if plugin.named_by != registered {
                    let previous = std::mem::replace(&mut plugin.named_by, registered);
                    replaced.names.insert(*id, previous);
                }
            }
            plugin.rollback_target = self.next_rollback(plugin);
            plugin.active = Some(active);
        }
        let configuration = registration.configuration().is_some();
        if configuration {
            replaced.configuration = self.node.configuration;
        }
        Ok(FollowWrite {
            registration: record.id,
            plugins: plugins.into_values().collect(),
            trials,
            configuration,
            replaced,
        })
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

    /// The name a registration gives `plugin`, or the one registered before it.
    fn name_given(
        &self,
        record: &RegistrationRecord,
        plugin: PluginId,
    ) -> Result<PluginName, RegistryError> {
        record
            .names
            .get(&plugin)
            .map_or_else(
                || self.registered_name(plugin, None).map(|(_, row)| row),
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

    /// Whether following `record` moved the name of `plugin` here and the plugin still has it.
    ///
    /// The owner's rollback of the registration then restores the name it replaced.
    pub fn name_stands(&self, record: &RegistrationRecord, plugin: &PluginRecord) -> bool {
        let moved = self
            .node
            .replaced
            .get(&record.id)
            .is_some_and(|replaced| replaced.names.contains_key(&plugin.id));
        // Following moves a name to the one registered as of the registration.
        let registered = self
            .registered_name(plugin.id, Some(record.id))
            .map(|(by, _)| by);
        moved && plugin.named_by == registered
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

/// Follow every registration accepted after the last one this node followed.
///
/// Only the references are written. The caller settles them, which loads the code they name,
/// and publishes what the node then runs. A failure leaves the registrations before it followed.
pub(super) async fn unfollowed(
    deps: &RegistryDeps,
    state: &mut State,
) -> Result<(), RegistryError> {
    for registration in deps.store.unfollowed().await? {
        let write = state.follow(&registration)?;
        factory::retain(deps, &write.plugins).await?;
        deps.store.follow(&write).await?;
        state.followed(registration, write);
    }
    Ok(())
}

impl Registry {
    /// The registry's state, brought up to the latest registration.
    ///
    /// Every intentional operation starts from it: a change is prepared, checked, planned and
    /// undone on the latest registration. Inspection reads the state as far as it has followed.
    pub(super) async fn current(&self) -> Result<MutexGuard<'_, State>, RegistryError> {
        let mut state = self.state.lock().await;
        self.catch_up(&mut state, BTreeMap::new()).await?;
        Ok(state)
    }

    /// Bring this node up to the latest registration, settle its references, and publish what
    /// it then runs.
    ///
    /// `handed` is code already loaded for a registration it follows; what a followed reference
    /// names and nobody handed over is loaded by settling, and recovered from when it cannot
    /// load.
    ///
    /// A failure leaves the node behind, and the next call takes up where this one stopped. A
    /// registration it did not follow is still unfollowed. One it followed and could not load
    /// left a reference without loaded code, which nothing else does. The state remembers why
    /// the last call failed, for the status to show.
    pub(super) async fn catch_up(
        &self,
        state: &mut State,
        handed: BTreeMap<CodeRef, Loaded>,
    ) -> Result<(), RegistryError> {
        let result = self.advance(state, handed).await;
        state.catch_up_failure = result.as_ref().err().cloned();
        result
    }

    /// Follow, settle and publish, each as far as it gets; the first failure is returned.
    async fn advance(
        &self,
        state: &mut State,
        handed: BTreeMap<CodeRef, Loaded>,
    ) -> Result<(), RegistryError> {
        let before = state.followed_through();
        let rested = state.runs_loaded_code();
        let followed = unfollowed(&self.deps, state).await;
        // Handed code belongs to the latest registration, which is followed only when all are.
        if followed.is_ok() {
            state.loaded.extend(handed);
        }
        let settled = settle::settle(&self.deps, state).await;
        let unchanged =
            rested && state.followed_through() == before && matches!(settled, Ok(false));
        let settled = settled.map(drop);
        if unchanged {
            return followed.and(settled);
        }
        // Something was written, or code that waited is loaded now. The view shows the state as
        // far as this got, so it never trails what the status reads beside it.
        let published = self.publish(state);
        followed.and(settled).and(published)
    }
}
