use super::catch_up::Behind;
use super::registration::Admitted;
use super::*;
use crate::{ActivationWrite, FollowWrite, NodeState, RegistryState};
use std::collections::BTreeSet;

/// Persisted references own lifetime; loaded adapters and names are projections.
pub(super) struct State {
    /// The registrations the control plane accepted, as far as this registry has read them:
    /// the registered layer, the same on every node that read as far.
    pub history: History,
    /// What runs on this node and how it fared.
    pub node: NodeState,
    /// The registrations of this node's own intent.
    pub node_history: History<NodeRegistration>,
    /// This node's identity.
    pub node_id: NodeId,
    /// This node's name, as the Space's member record gives it; nodes are not renamed.
    pub node_name: NodeName,
    /// Compiled code for every retained reference and this host's factory code.
    pub loaded: BTreeMap<CodeRef, Loaded>,
    /// This host's factory code, by the plugin it is reserved for.
    pub factory: BTreeMap<PluginId, ContentHash>,
    pub trial_successes: BTreeMap<GenerationCode, u32>,
    /// The targets of aligning that bring settings to this host's bytes, prepared once: the
    /// code loaded and checked, or why it cannot run here.
    ///
    /// Only the targets of references stale now are kept, so a declined alignment is evaluated
    /// again without loading again.
    pub aligning: BTreeMap<CodeRef, Result<Loaded, Cause>>,
    /// Why the last alignment was declined; none when nothing was stale or it aligned.
    pub declined: Option<DeclinedAlignment>,
    /// Each registration this node offered and has not followed past, by its command.
    ///
    /// Cleanup keeps the artifacts it names, which no accepted registration names yet. Once it
    /// is accepted, the node moves to the target it was admitted as the end of, while the node
    /// is still as it was then.
    pub offers: BTreeMap<CommandId, Admitted>,
    /// Why this node stays where it is while a later registration is accepted; none once it
    /// has followed through the latest.
    ///
    /// It is shown, and says which target was tried: what a catch-up still has to do is read
    /// from the facts.
    pub behind: Option<Behind>,
}

impl State {
    pub fn new(stored: RegistryState, node: NodeRef, factory: &[FactoryPlugin]) -> Self {
        Self {
            history: stored.registrations.into(),
            node: stored.node,
            node_history: stored.node_registrations.into(),
            node_id: node.id,
            node_name: node.name,
            loaded: BTreeMap::new(),
            factory: factory
                .iter()
                .map(|plugin| (plugin.id, ContentHash::of(plugin.artifact)))
                .collect(),
            trial_successes: BTreeMap::new(),
            aligning: BTreeMap::new(),
            declined: None,
            offers: BTreeMap::new(),
            behind: None,
        }
    }

    /// The last registration this node followed through; none before its first follow.
    pub fn followed_through(&self) -> Option<RegistrationId> {
        self.node.replaced.keys().next_back().copied()
    }

    /// The latest registration accepted, as far as this registry has read; none before the
    /// first.
    pub fn latest(&self) -> Option<RegistrationId> {
        self.history.latest()
    }

    /// The latest registration accepted, while this node has not followed through it; none once
    /// it has.
    pub fn latest_unfollowed(&self) -> Option<RegistrationId> {
        self.latest()
            .filter(|latest| Some(*latest) > self.followed_through())
    }

    /// Take in the accepted registrations this node has not followed through, as the store
    /// holds them now.
    pub fn read(&mut self, unfollowed: Vec<Registration>) {
        for registration in unfollowed {
            self.history.add(Arc::new(registration));
        }
    }

    /// Whether `registration` is the accepted registration of its number.
    pub fn accepted(&self, registration: &Registration) -> bool {
        self.history.get(registration.id) == Some(registration)
    }

    pub fn running_name(&self, plugin: PluginId) -> Option<&PluginName> {
        let record = self.node.plugins.get(&plugin)?;
        record.active.as_ref()?;
        self.history.name_here(record)
    }

    pub fn running_names(&self) -> BTreeMap<PluginName, PluginId> {
        self.node
            .plugins
            .keys()
            .filter_map(|id| self.running_name(*id).map(|name| (name.to_owned(), *id)))
            .collect()
    }

    /// The configuration that runs on this node.
    pub fn active_config(&self) -> Option<RegisteredUnit<Configuration>> {
        self.history.configuration(self.node.configuration)
    }

    /// A generation's standing on this node with the code it runs; factory code run as itself
    /// is never on trial.
    pub fn health(&self, code: CodeRef) -> Option<&Health> {
        self.node.health.get(&code.generation()?)
    }

    /// A plugin's reference with everything status shows about it.
    pub fn activation(
        &self,
        plugin: PluginId,
        reference: PluginActivation,
    ) -> Result<Activation, RegistryError> {
        let code = CodeRef {
            plugin,
            code: reference.code(),
        };
        let (artifact, settings) = self.history.content(code)?;
        Ok(Activation {
            source: self.history.source(code)?,
            health: self.health(code).cloned(),
            artifact,
            settings,
            reference,
        })
    }

    /// The code a plugin runs on this node.
    pub fn active(&self, plugin: PluginId) -> Option<CodeRef> {
        let active = self.node.plugins.get(&plugin)?.active?;
        Some(CodeRef {
            plugin,
            code: active.code(),
        })
    }

    /// Whether the code `plugin` runs on this node is loaded; false when it runs none.
    pub fn runs_loaded(&self, plugin: PluginId) -> bool {
        self.active(plugin)
            .is_some_and(|code| self.loaded.contains_key(&code))
    }

    /// Whether the code every plugin runs on this node is loaded.
    ///
    /// Every change of references loads what it activates before it is written, or recovers
    /// from what does not load; a start finds references whose code is yet to be loaded.
    pub fn runs_loaded_code(&self) -> bool {
        self.node
            .plugins
            .keys()
            .filter_map(|plugin| self.active(*plugin))
            .all(|code| self.loaded.contains_key(&code))
    }

    pub fn contents(&self) -> BTreeMap<PluginName, Option<Loaded>> {
        self.running_names()
            .into_iter()
            .map(|(name, id)| {
                let loaded = self
                    .active(id)
                    .and_then(|code| self.loaded.get(&code))
                    .cloned();
                (name, loaded)
            })
            .collect()
    }

    /// Take in what a follow wrote on this node.
    pub fn followed(&mut self, write: FollowWrite) {
        for trial in write.trials {
            self.node.health.insert(trial, Health::Trial);
        }
        self.node
            .plugins
            .extend(write.plugins.into_iter().map(|record| (record.id, record)));
        if let Some(configuration) = write.configuration {
            self.node.configuration = Some(configuration);
        }
        self.node.replaced.insert(write.through, write.replaced);
        // A number the node has followed through is settled: the offer that carried it was
        // accepted and is now run, or another registration took the number.
        self.offers
            .retain(|_, offer| offer.registration.id > write.through);
    }

    pub fn activated(&mut self, change: &ActivationWrite) {
        self.node.plugins.extend(
            change
                .plugins
                .iter()
                .cloned()
                .map(|record| (record.id, record)),
        );
        if let Some(config) = change.configuration {
            self.node.configuration = Some(config);
        }
        for trial in &change.trials {
            self.node.health.insert(*trial, Health::Trial);
        }
        for (code, failure) in &change.failed {
            self.node.health.insert(
                *code,
                Health::Failed {
                    failure: failure.clone(),
                },
            );
        }
    }

    /// Code every reference on this node retains: current and rollback targets.
    pub fn referenced(&self) -> impl Iterator<Item = CodeRef> {
        self.node.plugins.values().flat_map(|plugin| {
            [plugin.active, plugin.rollback_target]
                .into_iter()
                .flatten()
                .map(|reference| CodeRef {
                    plugin: plugin.id,
                    code: reference.code(),
                })
        })
    }

    /// The artifacts this state gives artifact cleanup to keep.
    ///
    /// They are those every reference on this node runs, those the registered code of each
    /// registered plugin names, and those a registration brings that this node offered and has
    /// not read the decision of. A plugin's registered code is what new settings for it run
    /// with, also where recovery has moved this node's reference off it.
    pub fn retained_artifacts(
        &self,
    ) -> Result<std::collections::HashSet<ContentHash>, RegistryError> {
        let mut retained: std::collections::HashSet<_> = self
            .offers
            .values()
            .flat_map(|offer| offer.registration.directories())
            .map(|directory| directory.artifact)
            .collect();
        for code in self.referenced() {
            retained.insert(self.history.artifact(code)?);
        }
        let latest = self.latest();
        let registered = self.history.names(latest).into_values();
        let selections = registered.filter_map(|plugin| self.history.selected(plugin, latest));
        retained.extend(
            selections.filter_map(|selection| Some(selection.source.directory()?.artifact)),
        );
        Ok(retained)
    }

    pub fn release(&mut self) {
        let retained: BTreeSet<_> = self
            .referenced()
            .chain(self.factory.iter().map(|(plugin, artifact)| CodeRef {
                plugin: *plugin,
                code: PluginCode::Factory {
                    artifact: *artifact,
                },
            }))
            .collect();
        self.loaded.retain(|code, _| retained.contains(code));
        let trials: BTreeSet<_> = self
            .node
            .plugins
            .keys()
            .filter_map(|plugin| self.active(*plugin)?.generation())
            .filter(|code| self.node.health.get(code) == Some(&Health::Trial))
            .collect();
        self.trial_successes.retain(|code, _| trials.contains(code));
    }

    /// This host's factory code for `plugin`, when the host reserves one.
    pub fn factory_code(&self, plugin: PluginId) -> Option<CodeRef> {
        let artifact = *self.factory.get(&plugin)?;
        Some(CodeRef {
            plugin,
            code: PluginCode::Factory { artifact },
        })
    }

    /// The view of this state running `config`, with the secrets `open` holds.
    pub fn view(
        &self,
        config: ActiveConfig,
        deps: &RegistryDeps,
        open: Arc<crate::OpenSecrets>,
    ) -> Result<View, RegistryError> {
        let admission = admission::evaluate(self.contents(), &deps.host_tool_names);
        let node = ActiveNode::of(&self.node_history)?;
        Ok(View {
            environment: Arc::new(node.settings.environment(&config.kernel.environment)),
            node,
            config,
            exports: self.exports(admission, open, &deps.factory, &deps.composer)?,
            instructions: self.history.instructions(self.followed_through()),
        })
    }
}
