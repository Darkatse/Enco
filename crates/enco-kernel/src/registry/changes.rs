//! What one registration changed, unit by unit, as history, status and results describe it.
use super::*;
use crate::NodeSettings;

/// What a registration did to one unit of the intent.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(untagged)]
pub enum UnitChange {
    /// A plugin changed.
    Plugin {
        /// The name it had once the registration stood; a removed plugin's is the one before.
        name: PluginName,
        /// What the registration did to it.
        #[serde(flatten)]
        change: PluginChangeKind,
    },
    /// A unit that is one file changed, in either scope.
    File {
        /// Where the file is in the home.
        path: IntentPath,
        /// What the registration did to it.
        #[serde(flatten)]
        change: FileChangeKind,
    },
}

/// What a registration did to a unit that is one file: the case [`FileChange`] records, and what
/// the content it gave is.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FileChangeKind {
    /// It gave a configuration file a document.
    Configuration {
        /// The sections that differ from the document before, as the owners of the tables divide
        /// them.
        sections: Vec<String>,
    },
    /// It gave a file of standing instructions a text, the first or in place of another.
    Instructions,
    /// It removed the file.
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
    /// The path of the unit, as history, status and rewind name it.
    pub fn path(&self) -> IntentPath {
        match self {
            Self::Plugin { name, .. } => IntentPath::Plugin(name.clone()),
            Self::File { path, .. } => path.clone(),
        }
    }
}

impl FileChangeKind {
    /// What `change` did to a configuration file of these `tables` that held `before` until then.
    fn of_configuration(
        change: FileChange<&Configuration>,
        before: Option<&Configuration>,
        tables: &[ConfigTable],
    ) -> Self {
        match change {
            FileChange::Content(configuration) => Self::Configuration {
                sections: configuration::changed_sections(
                    before.map(|before| &before.document),
                    &configuration.document,
                    tables,
                ),
            },
            FileChange::Removed => Self::Removed,
        }
    }

    /// What `change` did to a file of standing instructions.
    fn of_instructions(change: &FileChange<Instructions>) -> Self {
        match change {
            FileChange::Content(_) => Self::Instructions,
            FileChange::Removed => Self::Removed,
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
            changes.push(UnitChange::File {
                path: IntentPath::Configuration,
                change: FileChangeKind::of_configuration(
                    FileChange::Content(configuration),
                    before.as_ref().map(|before| &before.content),
                    &tables,
                ),
            });
        }
        let instructions = registration.instructions.iter();
        changes.extend(instructions.map(|(file, change)| UnitChange::File {
            path: IntentPath::Instructions(file.clone()),
            change: FileChangeKind::of_instructions(change),
        }));
        Ok(changes)
    }

    /// What `registration`, one of this node's own, changed.
    pub(super) fn node_changes(&self, registration: &NodeRegistration) -> Vec<UnitChange> {
        let configuration = registration.configuration.as_ref().map(|change| {
            let before = self.node_history.before(registration.id);
            let before = self.node_history.configuration(before);
            UnitChange::File {
                path: IntentPath::Node(NodeUnit::Configuration),
                change: FileChangeKind::of_configuration(
                    change.as_ref(),
                    before.as_ref().map(|before| &before.content),
                    &NodeSettings::TABLES,
                ),
            }
        });
        let instructions = registration.instructions.as_ref();
        let instructions = instructions.map(|change| UnitChange::File {
            path: IntentPath::Node(NodeUnit::Instructions),
            change: FileChangeKind::of_instructions(change),
        });
        configuration.into_iter().chain(instructions).collect()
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
                RegistryFault::Inconsistent(format!(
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
