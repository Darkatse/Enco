use super::catch_up::Behind;
use super::registration::Offer;
use super::*;
use crate::{NodeState, RegistryState};
use admission::{Admission, Composed, Composition};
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
    /// Compiled code for every retained reference, for what a stale one is to move to, and
    /// this host's factory code.
    pub loaded: BTreeMap<CodeRef, Loaded>,
    /// This host's factory code, by the plugin it is reserved for.
    pub factory: BTreeMap<PluginId, ContentHash>,
    pub trial_successes: BTreeMap<GenerationCode, u32>,
    /// Why the code a stale reference is to move to cannot run here, kept while it stays stale.
    pub unfit: BTreeMap<CodeRef, Cause>,
    /// Why the last alignment was declined; none when nothing was stale or it aligned.
    pub declined: Option<DeclinedAlignment>,
    /// Each registration this node offered and has not followed past, by its command.
    ///
    /// Cleanup keeps the artifacts it names, which no accepted registration names yet. Once it
    /// is accepted, the node moves to the target it was admitted as the end of, while the node
    /// is still as it was then.
    pub offers: BTreeMap<CommandId, Offer>,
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
            unfit: BTreeMap::new(),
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

    /// A generation's health on this node with the code it runs; factory code run as itself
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
        self.node.plugins.get(&plugin)?.active_code()
    }

    /// Whether the code `plugin` runs on this node is loaded; false when it runs none.
    pub fn runs_loaded(&self, plugin: PluginId) -> bool {
        self.active(plugin)
            .is_some_and(|code| self.loaded.contains_key(&code))
    }

    /// The plugin that runs under each name on this node.
    pub fn composition(&self) -> Composition {
        self.running_names()
            .into_iter()
            .filter_map(|(name, plugin)| {
                let composed = Composed {
                    code: self.active(plugin)?,
                    registered_name: self.history.registered_name(plugin, &name),
                };
                Some((name, composed))
            })
            .collect()
    }

    /// Whether the code under each name on this node can run, and why not.
    pub fn admission(&self, deps: &RegistryDeps) -> Admission {
        let loaded = |code: &CodeRef| self.loaded.get(code);
        admission::evaluate(&self.composition(), loaded, &deps.host_tool_names)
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

    /// Drop the code this node has no more use for, and the counts of trials that ended.
    pub fn release(&mut self) {
        let factory = self.factory.keys();
        let to_align = self.to_align(&self.node.plugins);
        let retained: BTreeSet<_> = self
            .referenced()
            .chain(to_align.values().filter_map(PluginRecord::active_code))
            .chain(factory.filter_map(|plugin| self.factory_code(*plugin)))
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

    /// The view of this state with the secrets `open` holds; fails when facts it holds cannot
    /// form one.
    pub fn view(
        &self,
        deps: &RegistryDeps,
        open: Arc<crate::OpenSecrets>,
    ) -> Result<View, RegistryError> {
        let config = self.running_config(deps)?.ok_or_else(|| {
            RegistryFault::Inconsistent("no configuration runs on this node".into())
        })?;
        let admission = self.admission(deps);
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
