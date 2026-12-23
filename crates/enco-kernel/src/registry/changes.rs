//! What one registration changed, unit by unit, as history, status and results describe it.
use super::*;

/// One path's accepted change, named at the registration where it happened.
#[derive(Debug, Clone)]
pub enum UnitChange {
    /// An accepted plugin change under its name at this registration.
    Plugin {
        /// Name at the time of the change.
        name: PluginName,
        /// What changed for this plugin.
        change: PluginChangeKind,
    },
    /// Configuration sections changed under their declared ownership; the registration that
    /// changes them is the configuration's identity.
    Configuration {
        /// Changed sections at the granularity declared by their owners.
        sections: Vec<String>,
    },
    /// A file of standing instructions was given a text, or removed.
    Instructions {
        /// Which file changed: the owner's, or a profile's.
        file: InstructionsFile,
        /// What the registration did to it.
        change: InstructionsChangeKind,
    },
    /// The node's own configuration, `node/config.toml`, was registered or removed.
    NodeConfiguration {
        /// What the registration did to it.
        change: NodeConfigurationChange,
    },
    /// The node instructions, `node/AGENTS.md`, were given a text, or removed.
    NodeInstructions {
        /// What the registration did to them.
        change: InstructionsChangeKind,
    },
}

/// What a registration did to one file of standing instructions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum InstructionsChangeKind {
    /// It registered a text for the file, the first or in place of another.
    Text,
    /// It removed the file's registered text.
    Removed,
}

/// What a registration did to one plugin: the case [`PluginChange`] records, and how the code it
/// gave the plugin stands on this node.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PluginChangeKind {
    /// It named a new plugin, and chose its code.
    Created {
        /// The code it chose.
        code: CodeChoice,
        /// How the code stands now on this node.
        here: Box<CodeState>,
    },
    /// It chose code for a named plugin.
    Code {
        /// The code it chose.
        code: CodeChoice,
        /// How the code stands now on this node.
        here: Box<CodeState>,
    },
    /// It gave new settings to the code registered before it.
    Settings {
        /// How the code with them stands now on this node.
        here: Box<CodeState>,
    },
    /// It gave the plugin another name.
    Renamed {
        /// The name before it.
        from: PluginName,
    },
    /// It removed the plugin.
    Removed,
}

/// How the code a registration gave a plugin, by choosing it or by giving it new settings, stands
/// now on one node.
///
/// It is judged by the reference the registration wrote while the plugin runs it, which may be on
/// another host's factory code, else by the one following it writes on this host.
#[derive(Debug, Clone, serde::Serialize)]
pub struct CodeState {
    /// Its health; absent when it was never tried here, and for factory code run as itself, which
    /// is never on trial.
    pub health: Option<Health>,
    /// Whether the plugin still runs it; a trial generation it does not run was never promoted.
    pub active: bool,
}

impl UnitChange {
    /// The public path used by history, status and rewind.
    pub fn path(&self) -> IntentPath {
        match self {
            Self::Plugin { name, .. } => IntentPath::Plugin(name.clone()),
            Self::Configuration { .. } => IntentPath::Configuration,
            Self::Instructions { file, .. } => IntentPath::Instructions(file.clone()),
            Self::NodeConfiguration { .. } => IntentPath::Node(NodeUnit::Configuration),
            Self::NodeInstructions { .. } => IntentPath::Node(NodeUnit::Instructions),
        }
    }
}

impl PluginChangeKind {
    /// How the code it gave the plugin stands now on this node; none when it gave it none.
    pub fn here(&self) -> Option<&CodeState> {
        match self {
            Self::Created { here, .. } | Self::Code { here, .. } | Self::Settings { here } => {
                Some(here)
            }
            Self::Renamed { .. } | Self::Removed => None,
        }
    }
}

impl State {
    /// What `registration`, one the history holds, changed, with how the code it gave stands now
    /// on this node.
    ///
    /// Fails only when it changes a plugin that had no name, which none planned on the
    /// registered intent does.
    pub(super) fn changes(
        &self,
        registration: &Registration,
        owners: &[TableOwner],
    ) -> Result<Vec<UnitChange>, RegistryError> {
        let plugins = registration.plugins.iter();
        let mut changes = plugins
            .map(|(plugin, change)| self.plugin_change(registration.id, *plugin, change))
            .collect::<Result<Vec<_>, _>>()?;
        if let Some(configuration) = &registration.configuration {
            let before = self.history.before(registration.id);
            let before = self.history.configuration(before);
            let tables: Vec<_> = configuration::tables(owners).collect();
            changes.push(UnitChange::Configuration {
                sections: configuration::changed_sections(
                    before.as_ref().map(|before| &before.content.document),
                    &configuration.document,
                    &tables,
                ),
            });
        }
        let instructions = registration.instructions.iter();
        changes.extend(instructions.map(|(file, text)| UnitChange::Instructions {
            file: file.clone(),
            change: match text {
                Some(_) => InstructionsChangeKind::Text,
                None => InstructionsChangeKind::Removed,
            },
        }));
        Ok(changes)
    }

    /// What `registration` changed by doing `change` to `plugin`.
    fn plugin_change(
        &self,
        registration: RegistrationId,
        plugin: PluginId,
        change: &PluginChange,
    ) -> Result<UnitChange, RegistryError> {
        let name_at = |at| {
            self.history.name(plugin, at).cloned().ok_or_else(|| {
                RegistryError::Intent(format!(
                    "registration {registration} changes unnamed plugin {plugin}"
                ))
            })
        };
        let before = self.history.before(registration);
        // A removed plugin is spoken of by the name it had.
        let name = name_at(match change {
            PluginChange::Removed => before,
            _ => Some(registration),
        })?;
        let here = || Box::new(self.code_state(registration, plugin));
        let change = match change {
            PluginChange::Created { code, .. } => PluginChangeKind::Created {
                code: *code,
                here: here(),
            },
            PluginChange::Code { code, .. } => PluginChangeKind::Code {
                code: *code,
                here: here(),
            },
            PluginChange::Settings { .. } => PluginChangeKind::Settings { here: here() },
            PluginChange::Renamed { .. } => PluginChangeKind::Renamed {
                from: name_at(before)?,
            },
            PluginChange::Removed => PluginChangeKind::Removed,
        };
        Ok(UnitChange::Plugin { name, change })
    }

    /// How the code `registration` gave `plugin` stands now on this node.
    fn code_state(&self, registration: RegistrationId, plugin: PluginId) -> CodeState {
        let running = self
            .node
            .plugins
            .get(&plugin)
            .and_then(|record| record.active)
            .filter(|active| active.registration() == Some(registration));
        let here = running.or_else(|| {
            let selection = self.history.selected(plugin, Some(registration))?;
            self.resolve(plugin, &selection)
        });
        let health = here.and_then(|here| {
            self.health(CodeRef {
                plugin,
                code: here.code(),
            })
        });
        CodeState {
            health: health.cloned(),
            active: running.is_some(),
        }
    }
}

impl serde::Serialize for UnitChange {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(serde::Serialize)]
        #[serde(untagged)]
        enum View<'a> {
            Plugin {
                name: &'a PluginName,
                #[serde(flatten)]
                change: &'a PluginChangeKind,
            },
            Configuration {
                kind: &'static str,
                sections: &'a [String],
            },
            Instructions {
                kind: &'static str,
                file: &'a InstructionsFile,
                change: InstructionsChangeKind,
            },
            NodeConfiguration {
                kind: &'static str,
                #[serde(flatten)]
                change: &'a NodeConfigurationChange,
            },
            NodeInstructions {
                kind: &'static str,
                change: InstructionsChangeKind,
            },
        }
        match self {
            Self::Plugin { name, change } => View::Plugin { name, change },
            Self::Configuration { sections } => View::Configuration {
                kind: "configuration",
                sections,
            },
            Self::Instructions { file, change } => View::Instructions {
                kind: "instructions",
                file,
                change: *change,
            },
            Self::NodeConfiguration { change } => View::NodeConfiguration {
                kind: "node_configuration",
                change,
            },
            Self::NodeInstructions { change } => View::NodeInstructions {
                kind: "node_instructions",
                change: *change,
            },
        }
        .serialize(serializer)
    }
}
