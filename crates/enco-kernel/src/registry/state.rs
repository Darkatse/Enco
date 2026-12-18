use super::catch_up::Behind;
use super::registration::Admitted;
use super::*;
use crate::{
    AcceptedIntent, ActivationWrite, FollowWrite, NodeIntent, NodeRecord, NodeState, RegistryState,
};
use std::collections::BTreeSet;

/// Persisted references own lifetime; loaded adapters and names are projections.
pub(super) struct State {
    /// The registrations the control plane accepted, as far as this registry has read them:
    /// the registered layer, the same on every node that read as far.
    pub intent: AcceptedIntent,
    /// What runs on this node and how it fared.
    pub node: NodeState,
    /// The registrations of this node's own intent.
    pub node_intent: NodeIntent,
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
    pub fn new(history: RegistryState, node: NodeRecord, factory: &[FactoryPlugin]) -> Self {
        Self {
            intent: history.intent,
            node: history.node,
            node_intent: history.node_intent,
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
        self.intent.registrations.keys().next_back().copied()
    }

    /// Take in the accepted registrations this node has not followed through, as the store
    /// holds them now.
    ///
    /// Those this registry has not read yet join the registered layer.
    pub fn read(&mut self, unfollowed: Vec<Registration>) {
        let latest = self.latest();
        for registration in unfollowed {
            if Some(registration.id()) > latest {
                self.intent.record(registration);
            }
        }
    }

    /// Whether `registration` is the accepted registration of its number, content included.
    pub fn accepted(&self, registration: &Registration) -> bool {
        let id = registration.id();
        let brought = |generation: &GenerationRecord| {
            self.intent.generations.get(&generation.id) == Some(generation)
        };
        self.intent.registrations.get(&id) == Some(registration.record())
            && registration.generations().iter().all(brought)
            && self.intent.configurations.get(&id) == registration.configuration()
            && self
                .intent
                .instructions
                .get(&id)
                .unwrap_or(&BTreeMap::new())
                == registration.instructions()
    }

    pub fn name_at(
        &self,
        plugin: PluginId,
        registration: Option<RegistrationId>,
    ) -> Option<&RegisteredName> {
        self.intent
            .registrations
            .get(&registration?)?
            .names
            .get(&plugin)
    }

    pub fn running_name(&self, plugin: PluginId) -> Option<&PluginName> {
        let record = self.node.plugins.get(&plugin)?;
        record.active.as_ref()?;
        self.name_at(plugin, record.named_by)?.name.as_ref()
    }

    pub fn running_names(&self) -> BTreeMap<PluginName, PluginId> {
        self.node
            .plugins
            .keys()
            .filter_map(|id| self.running_name(*id).map(|name| (name.to_owned(), *id)))
            .collect()
    }

    /// Accepted names remain distinct from names changed by mechanical recovery.
    pub fn registered_names(&self) -> BTreeMap<PluginName, PluginId> {
        self.registered_names_at(None)
    }

    pub fn registrations_through(
        &self,
        at: Option<RegistrationId>,
    ) -> std::collections::btree_map::Range<'_, RegistrationId, RegistrationRecord> {
        self.intent.registrations.range((
            std::ops::Bound::Unbounded,
            at.map_or(std::ops::Bound::Unbounded, std::ops::Bound::Included),
        ))
    }

    pub fn registered_name(
        &self,
        plugin: PluginId,
        at: Option<RegistrationId>,
    ) -> Option<(RegistrationId, &RegisteredName)> {
        self.registrations_through(at)
            .rev()
            .find_map(|(id, registration)| registration.names.get(&plugin).map(|name| (*id, name)))
    }

    pub fn registered_names_at(
        &self,
        at: Option<RegistrationId>,
    ) -> BTreeMap<PluginName, PluginId> {
        let mut names = BTreeMap::new();
        for (_, registration) in self.registrations_through(at) {
            for (id, registered) in &registration.names {
                names.retain(|_, plugin| plugin != id);
                if let Some(name) = &registered.name {
                    names.insert(name.clone(), *id);
                }
            }
        }
        names
    }

    pub fn registered_config(&self) -> Option<&ConfigGeneration> {
        self.registered_config_at(None)
    }

    pub fn registered_config_at(&self, at: Option<RegistrationId>) -> Option<&ConfigGeneration> {
        let (last, _) = self.registrations_through(at).next_back()?;
        self.intent
            .configurations
            .range(..=*last)
            .next_back()
            .map(|(_, config)| config)
    }

    /// The configuration that runs on this node.
    pub fn active_config(&self) -> Option<&ConfigGeneration> {
        self.intent.configurations.get(&self.node.configuration?)
    }

    /// A registered generation's content.
    pub fn generation(&self, id: GenerationId) -> Result<&GenerationRecord, RegistryError> {
        self.intent
            .generations
            .get(&id)
            .ok_or(RegistryError::UnknownGeneration(id))
    }

    /// The artifact a plugin's code runs: the bytes a generation names, or the factory code it
    /// runs with.
    pub fn artifact(&self, code: CodeRef) -> Result<ContentHash, RegistryError> {
        if let Some(artifact) = code.code.factory() {
            return Ok(artifact);
        }
        let id = code
            .generation()
            .map(|generation| generation.id)
            .ok_or_else(|| RegistryError::Intent(format!("{code:?} names no bytes")))?;
        self.generation(id)?
            .artifact()
            .ok_or_else(|| RegistryError::Intent(format!("generation {id} follows the host")))
    }

    /// The bytes and settings a plugin's code runs: factory code run as itself has empty
    /// settings.
    pub fn content(&self, code: CodeRef) -> Result<(ContentHash, PluginSettings), RegistryError> {
        let settings = match code.generation() {
            Some(generation) => self.generation(generation.id)?.settings.clone(),
            None => PluginSettings::default(),
        };
        Ok((self.artifact(code)?, settings))
    }

    /// A generation's standing on this node with the code it runs; factory code run as itself
    /// is never on trial.
    pub fn health(&self, code: CodeRef) -> Option<&Health> {
        self.node.health.get(&code.generation()?)
    }

    /// How the bytes `generation` runs entered the registry, for both layers; factory code run
    /// as itself has no generation.
    ///
    /// Settings follow the bytes they reuse. Each step back names an earlier registration, as
    /// every [`Registration`] guarantees, so the trace arrives.
    pub fn source(&self, generation: Option<GenerationId>) -> Result<CodeSource, RegistryError> {
        let Some(mut id) = generation else {
            return Ok(CodeSource::Factory);
        };
        loop {
            match &self.generation(id)?.origin {
                Origin::Settings { based_on, .. } => id.registration = *based_on,
                Origin::Directory { source, .. } => {
                    return Ok(CodeSource::Directory {
                        registration: id.registration,
                        source: *source,
                    });
                }
                Origin::Factory | Origin::FactorySettings => return Ok(CodeSource::Factory),
            }
        }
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
        let (artifact, settings) = self.content(code)?;
        let origin = code
            .generation()
            .map(|generation| {
                self.generation(generation.id)
                    .map(|record| record.origin.clone())
            })
            .transpose()?;
        Ok(Activation {
            source: self.source(code.generation().map(|generation| generation.id))?,
            health: self.health(code).cloned(),
            artifact,
            settings,
            origin,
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

    pub fn next_registration(&self) -> RegistrationId {
        RegistrationId(self.latest().map_or(1, |id| id.0 + 1))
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
            .retain(|_, offer| offer.registration.id() > write.through);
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
    /// registered plugin names, and those a registration names that this node offered and has
    /// not read the decision of. A plugin's registered code is what new settings for it run
    /// with, also where recovery has moved this node's reference off it.
    pub fn retained_artifacts(
        &self,
    ) -> Result<std::collections::HashSet<ContentHash>, RegistryError> {
        let mut retained: std::collections::HashSet<_> = self
            .offers
            .values()
            .flat_map(|offer| offer.registration.generations())
            .filter_map(GenerationRecord::artifact)
            .collect();
        for code in self.referenced() {
            retained.insert(self.artifact(code)?);
        }
        for plugin in self.registered_names().into_values() {
            if let Some(RegisteredSource::Directory { artifact, .. }) =
                self.registered_source(plugin, None)?
            {
                retained.insert(artifact);
            }
        }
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
        let node = self.active_node(None)?;
        Ok(View {
            environment: Arc::new(node.settings.environment(&config.kernel.environment)),
            node,
            config,
            exports: self.exports(admission, open, &deps.factory, &deps.composer)?,
            instructions: self.instructions_in_effect(),
        })
    }
}
