//! The registered intent used by management and inspection, independent of running references.
mod changed;
use super::*;
pub use changed::ChangedBy;

/// Only the facts needed to compare and prepare new intent.
#[derive(Clone)]
pub struct RegisteredIntent<N = NodeName> {
    /// Absent only while preparing the first registration.
    pub base: Option<RegistrationBase>,
    /// Accepted and host-reserved names with their immutable identities.
    pub plugins: BTreeMap<PluginName, RegisteredPlugin>,
    /// Each registered file of standing instructions.
    pub instructions: BTreeMap<InstructionsFile, RegisteredInstructions>,
    /// Which registration last changed each Space unit path in the home.
    pub changed: BTreeMap<IntentPath, ChangedBy<N>>,
}

/// An accepted history position always has a complete configuration.
#[derive(Clone)]
pub struct RegistrationBase {
    /// Latest registration included in this view.
    pub id: RegistrationId,
    /// Configuration selected by the latest configuration registration in the view.
    pub configuration: ConfigGeneration,
}

impl<N> RegisteredIntent<N> {
    /// The accepted position, absent only during bootstrap preparation.
    pub fn registration(&self) -> Option<RegistrationId> {
        self.base.as_ref().map(|base| base.id)
    }

    /// The accepted configuration, absent only during bootstrap preparation.
    pub fn configuration(&self) -> Option<&ConfigGeneration> {
        self.base.as_ref().map(|base| &base.configuration)
    }

    /// Require an accepted view for inspection or restoration.
    pub fn accepted(&self) -> Result<&RegistrationBase, RegistryError> {
        self.base.as_ref().ok_or(RegistryError::NoRegistrations)
    }
    pub(super) fn source_of(&self, id: PluginId) -> Option<ContentHash> {
        self.plugin_by_id(id)
            .and_then(|(_, plugin)| plugin.source())
    }

    pub(super) fn text_of(&self, file: &InstructionsFile) -> Option<&Instructions> {
        self.instructions.get(file).map(|held| &held.text)
    }

    /// The name and intent of a plugin identity.
    pub fn plugin_by_id(&self, id: PluginId) -> Option<(&PluginName, &RegisteredPlugin)> {
        self.plugins.iter().find(|(_, plugin)| plugin.id == id)
    }

    /// Which accepted registration last changed `path` in the home, if any has.
    pub fn changed_by(&self, path: &IntentPath) -> Option<&ChangedBy<N>> {
        self.changed.get(path)
    }
}

impl RegisteredIntent<NodeId> {
    /// This intent with each offering node named as `names` name it.
    pub(super) fn named(
        self,
        names: &BTreeMap<NodeId, NodeName>,
    ) -> Result<RegisteredIntent, RegistryError> {
        let changed = self
            .changed
            .into_iter()
            .map(|(path, by)| Ok((path, by.named(names)?)))
            .collect::<Result<_, RegistryError>>()?;
        Ok(RegisteredIntent {
            base: self.base,
            plugins: self.plugins,
            instructions: self.instructions,
            changed,
        })
    }
}

/// An accepted name, plus the code choice and current host implementation available to it.
#[derive(Clone, serde::Serialize)]
pub struct RegisteredPlugin {
    /// Immutable plugin identity.
    pub id: PluginId,
    /// Registration that supplied this name; absent for a newly supplied factory name.
    pub named_by: Option<RegistrationId>,
    /// What the latest registration that chose code for it chose; absent for a factory name
    /// that none has given code.
    pub code: Option<RegisteredSource>,
    /// Code selected by the latest registration that gave the plugin code; absent for a name
    /// this host reserves that no registration has given code.
    pub selected: Option<Selection>,
    /// Host-owned code, when the name is reserved.
    pub factory: Option<FactoryStatus>,
}

/// The code the registered intent selects for a plugin, and how it stands on this node.
///
/// The selection is intent, the same on every node: code that follows the host names no bytes.
#[derive(Clone, serde::Serialize)]
pub struct Selection {
    /// The registration that selected it.
    pub registration: RegistrationId,
    /// The settings it runs with; factory code run as itself runs with empty settings.
    pub settings: PluginSettings,
    /// The code the generation it brought runs with, absent for factory code run as itself.
    pub origin: Option<Origin>,
    /// How its code entered the registry.
    pub source: CodeSource,
    /// The reference following it writes on this node.
    ///
    /// It runs this host's factory code when it follows the host, and is absent when it does
    /// and this host ships none for the plugin.
    pub here: Option<PluginActivation>,
    /// The standing of `here` on this node; absent when it was never tried here, and for
    /// factory code run as itself, which is never on trial.
    pub health: Option<Health>,
}

/// One reference on this node and where its code came from.
#[derive(Clone, serde::Serialize)]
pub struct Activation {
    /// The selected code, a generation or factory code with empty settings, and the
    /// registration that selected it; factory code no registration chose has none.
    pub reference: PluginActivation,
    /// The component bytes it runs: those its generation names, or the factory code.
    pub artifact: ContentHash,
    /// The settings it runs with; factory code run as itself runs with empty settings.
    pub settings: PluginSettings,
    /// The code its generation runs with, absent for factory code run as itself.
    pub origin: Option<Origin>,
    /// Its standing on this node, absent for factory code, which is never on trial.
    pub health: Option<Health>,
    /// How its code entered the registry.
    pub source: CodeSource,
}

/// How the bytes a plugin runs entered the registry; new settings keep the source of the bytes
/// they reuse.
#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CodeSource {
    /// Code shipped with a host, registered or not.
    Factory,
    /// A registered source directory.
    Directory {
        /// Registration that registered the directory.
        registration: RegistrationId,
        /// The directory's content, as stored when it was registered.
        source: ContentHash,
    },
}

impl RegisteredPlugin {
    /// Address of the accepted source directory, absent when following factory code.
    pub fn source(&self) -> Option<ContentHash> {
        self.code.as_ref()?.source()
    }

    /// Whether the name is one this host reserves that no registration has given code yet.
    pub fn unregistered_factory(&self) -> bool {
        self.factory.is_some() && self.code.is_none()
    }
}

/// The code a registration chose for a plugin by intent, independent of mechanical recovery.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RegisteredSource {
    /// A source directory in the home.
    Directory {
        /// The registration that registered the directory.
        registration: RegistrationId,
        /// Content-addressed source tree owned by the store.
        source: ContentHash,
        /// Content address of the SDK the directory was built with.
        sdk: ContentHash,
        /// The component bytes the directory was built into.
        artifact: ContentHash,
    },
    /// The host's factory code, which names no bytes: each node runs its own host's.
    Factory {
        /// The registration that chose to follow the host.
        registration: RegistrationId,
    },
}

impl RegisteredSource {
    /// What a registration that gave a plugin code chose for it; none for new settings, which
    /// choose no code and leave the earlier choice standing.
    ///
    /// `brought` is the generation the registration brought for the plugin, absent when it
    /// activated factory code as itself, which is choosing to follow the host.
    pub(super) fn chosen(
        registration: RegistrationId,
        brought: Option<&GenerationRecord>,
    ) -> Option<Self> {
        match brought.map(|record| &record.origin) {
            None | Some(Origin::Factory) => Some(Self::Factory { registration }),
            Some(Origin::Directory {
                source,
                sdk,
                artifact,
            }) => Some(Self::Directory {
                registration,
                source: *source,
                sdk: *sdk,
                artifact: *artifact,
            }),
            Some(Origin::Settings { .. } | Origin::FactorySettings) => None,
        }
    }

    /// The registration that made the choice.
    pub fn registration(&self) -> RegistrationId {
        match self {
            Self::Directory { registration, .. } | Self::Factory { registration } => *registration,
        }
    }

    /// Address of the selected source directory, absent for factory code.
    pub fn source(&self) -> Option<ContentHash> {
        match self {
            Self::Directory { source, .. } => Some(*source),
            Self::Factory { .. } => None,
        }
    }

    /// The component bytes the selected source directory was built into, absent for factory
    /// code.
    pub fn artifact(&self) -> Option<ContentHash> {
        match self {
            Self::Directory { artifact, .. } => Some(*artifact),
            Self::Factory { .. } => None,
        }
    }

    /// A source build matches only a registered directory choice, even when factory bytes coincide.
    pub fn matches_source_artifact(&self, artifact: ContentHash) -> bool {
        self.artifact() == Some(artifact)
    }
}

/// The code this host ships for a name it reserves.
#[derive(Clone, serde::Serialize)]
pub struct FactoryStatus {
    /// Name reserved by the host.
    pub name: PluginName,
    /// Content address of this host's factory code.
    pub artifact: ContentHash,
}

impl Registry {
    /// The registered intent as of `at`, or of the latest registration, without runtime status
    /// or generation history.
    ///
    /// The accepted registrations are read first, so the latest is the one the control plane
    /// accepted last, whether or not this node has followed through it: a change is prepared
    /// on that. Nothing is followed.
    pub async fn registered_intent(
        &self,
        at: Option<RegistrationId>,
    ) -> Result<RegisteredIntent, RegistryError> {
        let intent = {
            let state = self.read().await?;
            if let Some(id) = at
                && !state.intent.registrations.contains_key(&id)
            {
                return Err(state.unknown_registration(id));
            }
            state.registered_intent(&self.deps.factory, at)?
        };
        intent.named(&self.node_names().await?)
    }
}

impl State {
    pub fn registered_intent(
        &self,
        factories: &[FactoryPlugin],
        at: Option<RegistrationId>,
    ) -> Result<RegisteredIntent<NodeId>, RegistryError> {
        let plugins = self
            .registered_identities_at(factories, at)
            .into_iter()
            .map(|(name, id)| {
                let code = self.registered_source(id, at)?;
                let factory =
                    factories
                        .iter()
                        .find(|factory| factory.name == name)
                        .map(|factory| FactoryStatus {
                            name: factory.name.clone(),
                            artifact: self.factory[&factory.id],
                        });
                let selected = self.selection(id, at)?;
                if selected.is_none() && factory.is_none() {
                    return Err(RegistryError::Intent(format!(
                        "registered plugin {name} has no code"
                    )));
                }
                Ok((
                    name,
                    RegisteredPlugin {
                        id,
                        named_by: self
                            .registered_name(id, at)
                            .map(|(registration, _)| registration),
                        code,
                        selected,
                        factory,
                    },
                ))
            })
            .collect::<Result<_, RegistryError>>()?;
        let base = self
            .registrations_through(at)
            .next_back()
            .map(|(id, _)| -> Result<RegistrationBase, RegistryError> {
                let configuration = self
                    .registered_config_at(at)
                    .ok_or_else(|| {
                        RegistryError::Intent(format!("registration {id} has no configuration"))
                    })?
                    .clone();
                Ok(RegistrationBase {
                    id: *id,
                    configuration,
                })
            })
            .transpose()?;
        Ok(RegisteredIntent {
            base,
            plugins,
            instructions: self.instructions_at(at),
            changed: self.changed_by(at)?,
        })
    }

    /// Accepted names plus host-reserved names: the one mapping intent changes use for identity.
    pub fn registered_identities(
        &self,
        factories: &[FactoryPlugin],
    ) -> BTreeMap<PluginName, PluginId> {
        self.registered_identities_at(factories, None)
    }

    fn registered_identities_at(
        &self,
        factories: &[FactoryPlugin],
        at: Option<RegistrationId>,
    ) -> BTreeMap<PluginName, PluginId> {
        let mut identities = self.registered_names_at(at);
        for factory in factories {
            identities.entry(factory.name.clone()).or_insert(factory.id);
        }
        identities
    }

    /// The code the latest registration through `at` that gave `plugin` code selected.
    fn selection(
        &self,
        plugin: PluginId,
        at: Option<RegistrationId>,
    ) -> Result<Option<Selection>, RegistryError> {
        let Some((registration, code)) = self
            .registrations_through(at)
            .rev()
            .find_map(|(id, record)| Some((*id, *record.code.get(&plugin)?)))
        else {
            return Ok(None);
        };
        let brought = match code {
            RegisteredCode::Generation => Some(self.generation(GenerationId {
                registration,
                plugin,
            })?),
            RegisteredCode::Factory => None,
        };
        let here = self.resolve(plugin, registration, code, brought);
        Ok(Some(Selection {
            registration,
            settings: brought
                .map(|record| record.settings.clone())
                .unwrap_or_default(),
            origin: brought.map(|record| record.origin.clone()),
            source: self.source(brought.map(|record| record.id))?,
            health: here.and_then(|here| {
                self.health(CodeRef {
                    plugin,
                    code: here.code(),
                })
                .cloned()
            }),
            here,
        }))
    }

    /// The latest code a registration chose for `plugin` by intent; a settings change chooses
    /// none and leaves it standing.
    pub fn registered_source(
        &self,
        plugin: PluginId,
        at: Option<RegistrationId>,
    ) -> Result<Option<RegisteredSource>, RegistryError> {
        for (registration, record) in self.registrations_through(at).rev() {
            let Some(registered) = record.code.get(&plugin) else {
                continue;
            };
            let brought = match registered {
                RegisteredCode::Generation => Some(self.generation(GenerationId {
                    registration: *registration,
                    plugin,
                })?),
                RegisteredCode::Factory => None,
            };
            if let Some(chosen) = RegisteredSource::chosen(*registration, brought) {
                return Ok(Some(chosen));
            }
        }
        Ok(None)
    }
}
