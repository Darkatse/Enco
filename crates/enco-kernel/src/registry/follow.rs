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
    /// the name it runs under here; one that does not run here takes its registered name.
    pub fn follow(&self, registration: &Registration) -> FollowWrite {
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
        for (id, code) in &record.code {
            let plugin = plugins.entry(*id).or_insert_with(|| self.reference(*id));
            if plugin.active.is_none() && !record.names.contains_key(id) {
                let registered = self.registered_name(*id, None).map(|(by, _)| by);
                if plugin.named_by != registered {
                    let previous = std::mem::replace(&mut plugin.named_by, registered);
                    replaced.names.insert(*id, previous);
                }
            }
            plugin.rollback_target = self.next_rollback(plugin);
            plugin.active = Some(PluginActivation::registered(record.id, *code));
        }
        let configuration = registration.configuration().is_some();
        if configuration {
            replaced.configuration = self.node.configuration;
        }
        FollowWrite {
            registration: record.id,
            plugins: plugins.into_values().collect(),
            trials: registration
                .generations()
                .iter()
                .map(|generation| generation.id)
                .collect(),
            configuration,
            replaced,
        }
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
    fn reference(&self, id: PluginId) -> PluginRecord {
        self.node.plugins.get(&id).cloned().unwrap_or(PluginRecord {
            id,
            named_by: None,
            active: None,
            rollback_target: None,
        })
    }

    /// The code being replaced becomes the rollback target only when it may serve as one:
    /// factory code always, a generation once healthy on this node.
    fn next_rollback(&self, plugin: &PluginRecord) -> Option<PluginActivation> {
        let serves = |active: PluginActivation| match active.code().generation(plugin.id) {
            None => true,
            Some(id) => self.node.health.get(&id) == Some(&Health::Healthy),
        };
        match plugin.active {
            Some(active) if serves(active) => Some(active),
            _ => plugin.rollback_target,
        }
    }
}

/// Follow every registration accepted after the last one this node followed.
///
/// Only the references are written. The code they name is loaded by the caller, which also
/// publishes what the node then runs. A failure leaves the registrations before it followed.
pub(super) async fn unfollowed(
    deps: &RegistryDeps,
    state: &mut State,
) -> Result<(), RegistryError> {
    for registration in deps.store.unfollowed().await? {
        let write = state.follow(&registration);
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

    /// Bring this node up to the latest registration and publish what it then runs.
    ///
    /// `handed` is code already loaded for a registration it follows; what a followed reference
    /// names and nobody handed over is loaded here, and recovered from when it cannot load.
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
        state.catch_up_failure = result.as_ref().err().map(ToString::to_string);
        result
    }

    /// Follow, load and publish, each as far as it gets; the first failure is returned.
    async fn advance(
        &self,
        state: &mut State,
        handed: BTreeMap<CodeRef, Loaded>,
    ) -> Result<(), RegistryError> {
        let before = state.followed_through();
        let followed = unfollowed(&self.deps, state).await;
        // Handed code belongs to the latest registration, which is followed only when all are.
        if followed.is_ok() {
            state.loaded.extend(handed);
        }
        if state.followed_through() == before && state.runs_loaded_code() {
            return followed;
        }
        let restored = activation::restore(&self.deps, state).await;
        // The references moved, or name code not loaded yet. The view shows them as far as this
        // got, so it never trails the state that the status reads beside it.
        let published = self.publish(state);
        followed.and(restored).and(published)
    }
}
