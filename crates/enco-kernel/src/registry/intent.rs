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
    pub instructions: BTreeMap<InstructionsFile, RegisteredUnit<Instructions>>,
    /// Which registration last changed each Space unit path in the home.
    pub changed: BTreeMap<IntentPath, ChangedBy<N>>,
}

/// An accepted history position always has a complete configuration.
#[derive(Clone)]
pub struct RegistrationBase {
    /// Latest registration included in this view.
    pub id: RegistrationId,
    /// The registered configuration.
    pub configuration: RegisteredUnit<Configuration>,
}

/// One unit of the intent as registered: its content, and the registration that left it so.
///
/// `R` is how a registration of the unit's scope is named.
#[derive(Debug, Clone, PartialEq)]
pub struct RegisteredUnit<T, R = RegistrationId> {
    /// The registration that last changed the unit.
    pub registration: R,
    /// What the unit holds.
    pub content: T,
}

impl<N> RegisteredIntent<N> {
    /// The accepted position, absent only during bootstrap preparation.
    pub fn registration(&self) -> Option<RegistrationId> {
        self.base.as_ref().map(|base| base.id)
    }

    /// The accepted configuration, absent only during bootstrap preparation.
    pub fn configuration(&self) -> Option<&RegisteredUnit<Configuration>> {
        self.base.as_ref().map(|base| &base.configuration)
    }

    /// Require an accepted view for inspection or restoration.
    pub fn accepted(&self) -> Result<&RegistrationBase, RegistryError> {
        self.base.as_ref().ok_or(RegistryError::NoRegistrations)
    }

    /// The files of the source directory registered for a plugin identity, by their address.
    pub fn tree_of(&self, id: PluginId) -> Option<ContentHash> {
        let (_, plugin) = self.plugin_by_id(id)?;
        Some(plugin.directory()?.tree)
    }

    pub(super) fn configuration_source(&self) -> Option<ContentHash> {
        Some(self.configuration()?.content.source)
    }

    pub(super) fn text_of(&self, file: &InstructionsFile) -> Option<&Instructions> {
        self.instructions.get(file).map(|held| &held.content)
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

/// A name the registered intent holds or this host reserves: what it is registered to run, and
/// what that is on this node.
#[derive(Clone, serde::Serialize)]
pub struct RegisteredPlugin {
    /// Immutable plugin identity.
    pub id: PluginId,
    /// What the name is registered to run; absent while no registration has given it, as for a
    /// name this host newly reserves.
    pub selected: Option<Selection>,
    /// The code that is on this node; absent without a selection, and when the selection follows
    /// the host and this host ships no factory code for the plugin.
    pub here: Option<LocalCode>,
    /// Host-owned code, when the name is reserved.
    pub factory: Option<FactoryStatus>,
}

/// What a plugin is registered to run, with the registrations that left it so.
///
/// It is intent, the same on every node: code that follows the host names no bytes.
#[derive(Clone, serde::Serialize)]
pub struct Selection {
    /// The registration that gave the plugin its name.
    pub named_by: RegistrationId,
    /// The registration that gave it the settings, alone or with the code.
    pub registration: RegistrationId,
    /// The settings the code runs with; factory code with empty ones runs as itself.
    pub settings: PluginSettings,
    /// Where the code came from: the choice that registration made, or the last one before it.
    pub source: CodeSource,
}

/// The code a selection runs on this node.
#[derive(Clone, serde::Serialize)]
pub struct LocalCode {
    /// The reference following the selection writes here, on this host's factory code when the
    /// selection follows the host.
    pub reference: PluginActivation,
    /// Its health; absent when it was never tried here, and for factory code run as itself, which
    /// is never on trial.
    pub health: Option<Health>,
}

/// One reference on this node and where its code came from.
#[derive(Clone, serde::Serialize)]
pub struct Activation {
    /// The selected code, a generation or factory code with empty settings, and the
    /// registration that selected it; factory code no registration chose has none.
    pub reference: PluginActivation,
    /// The component bytes it runs: those of its source directory, or the factory code.
    pub artifact: ContentHash,
    /// The settings it runs with; factory code run as itself runs with empty settings.
    pub settings: PluginSettings,
    /// Its standing on this node, absent for factory code, which is never on trial.
    pub health: Option<Health>,
    /// Where the code came from.
    pub source: CodeSource,
}

/// Where the code a plugin runs came from; new settings leave it as it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CodeSource {
    /// Code shipped with a host, registered or not. It names no bytes: each node runs its own
    /// host's.
    Factory,
    /// A registered source directory.
    Directory {
        /// The registration that chose the directory.
        registration: RegistrationId,
        /// The directory it chose.
        #[serde(flatten)]
        directory: SourceDirectory,
    },
}

impl CodeSource {
    /// The source of the code `registration` chose.
    pub(super) fn chosen(registration: RegistrationId, choice: &CodeChoice) -> Self {
        match *choice {
            CodeChoice::Factory => Self::Factory,
            CodeChoice::Directory(directory) => Self::Directory {
                registration,
                directory,
            },
        }
    }

    /// The source directory, absent for factory code.
    pub fn directory(&self) -> Option<&SourceDirectory> {
        match self {
            Self::Directory { directory, .. } => Some(directory),
            Self::Factory => None,
        }
    }
}

impl RegisteredPlugin {
    /// Where the registered code came from; absent while no registration has given the name.
    pub fn source(&self) -> Option<&CodeSource> {
        Some(&self.selected.as_ref()?.source)
    }

    /// The registered source directory; absent as `source` is, and for a plugin that follows the
    /// host.
    ///
    /// A build of a directory is the registered code only when it gave this one's bytes, even
    /// where those are the bytes of a factory plugin.
    pub fn directory(&self) -> Option<&SourceDirectory> {
        self.source()?.directory()
    }

    /// Whether the name is one this host reserves that no registration has given code yet.
    pub fn unregistered_factory(&self) -> bool {
        self.selected.is_none()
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
                && state.history.get(id).is_none()
            {
                return Err(state.unknown_registration(id));
            }
            state.registered_intent(&self.deps.factory, at.or(state.latest()))?
        };
        intent.named(&self.node_names().await?)
    }
}

impl State {
    /// The registered intent at `at`, a point of the history.
    pub fn registered_intent(
        &self,
        factories: &[FactoryPlugin],
        at: Option<RegistrationId>,
    ) -> Result<RegisteredIntent<NodeId>, RegistryError> {
        let shipped = |factory: &FactoryPlugin| FactoryStatus {
            name: factory.name.clone(),
            artifact: self.factory[&factory.id],
        };
        let mut plugins = BTreeMap::new();
        for (name, id) in self.history.names(at) {
            let selection = self.history.selected(id, at).ok_or_else(|| {
                RegistryError::Intent(format!("registered plugin {name} has no code"))
            })?;
            let factory = factories.iter().find(|factory| factory.name == name);
            let plugin = RegisteredPlugin {
                id,
                here: self.local_code(id, &selection),
                selected: Some(selection),
                factory: factory.map(shipped),
            };
            plugins.insert(name, plugin);
        }
        for factory in factories {
            plugins
                .entry(factory.name.clone())
                .or_insert_with(|| RegisteredPlugin {
                    id: factory.id,
                    selected: None,
                    here: None,
                    factory: Some(shipped(factory)),
                });
        }
        let base = at
            .map(|id| {
                let configuration = self.history.configuration(at).ok_or_else(|| {
                    RegistryError::Intent(format!("registration {id} has no configuration"))
                })?;
                Ok::<_, RegistryError>(RegistrationBase { id, configuration })
            })
            .transpose()?;
        Ok(RegisteredIntent {
            base,
            plugins,
            instructions: self.history.instructions(at),
            changed: self.changed_by(at),
        })
    }

    /// What `selection`, left to `plugin` by the registrations, runs on this node.
    fn local_code(&self, plugin: PluginId, selection: &Selection) -> Option<LocalCode> {
        let reference = self.resolve(plugin, selection)?;
        let health = self.health(CodeRef {
            plugin,
            code: reference.code(),
        });
        Some(LocalCode {
            reference,
            health: health.cloned(),
        })
    }
}
