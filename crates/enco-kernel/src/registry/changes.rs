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

/// Accepted changes to one plugin; each variant carries only its own facts.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PluginChangeKind {
    /// A previously unnamed plugin acquired a name.
    Created,
    /// The accepted name changed while retaining the plugin.
    Renamed {
        /// Name before this registration.
        from: PluginName,
    },
    /// The accepted name was removed.
    Removed,
    /// Source selected new code.
    Code {
        /// Selected code and how it stands now.
        selected: Box<SelectedCode>,
    },
    /// The host's factory code was selected.
    Factory {
        /// Selected code and how it stands now.
        selected: Box<SelectedCode>,
    },
    /// New settings were paired with the plugin's registered code.
    Settings {
        /// Selected code and how it stands now.
        selected: Box<SelectedCode>,
    },
}

/// Code a registration selected, as it stands now on this node.
///
/// It stands as the reference the registration wrote while its plugin runs it, else as
/// following it writes on this host.
#[derive(Debug, Clone, serde::Serialize)]
pub struct SelectedCode {
    /// Its standing on this node, absent for factory code, which is never on trial.
    pub health: Option<Health>,
    /// Whether its plugin still runs it; a trial generation that does not was never promoted.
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
    /// Code selected by this change, including factory code it followed.
    pub fn selected(&self) -> Option<&SelectedCode> {
        match self {
            Self::Code { selected } | Self::Factory { selected } | Self::Settings { selected } => {
                Some(selected)
            }
            Self::Created | Self::Renamed { .. } | Self::Removed => None,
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
