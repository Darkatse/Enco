use crate::{ContentHash, GenerationId, NodeId, PluginId, RegistrationId};
use serde::{Deserialize, Serialize};

/// A node-qualified capability, displayed as `name@node`; the model sees only `name`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CapabilityId {
    /// Node exporting this capability.
    pub node: NodeId,
    /// Tool name within the exporting node.
    pub name: String,
}

/// A plugin's code, named within the plugin; WIT calls it `plugin-code`.
///
/// Records that already belong to one plugin hold this; [`CodeRef`] adds the plugin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PluginCode {
    /// The settings one registration gave the plugin, with the code they run with.
    Generation {
        /// The registration that gave them.
        registration: RegistrationId,
        /// Content address of the factory code it runs with, when the generation follows the
        /// host; absent when it runs what a registered source directory was built into.
        factory: Option<ContentHash>,
    },
    /// Code shipped with a host, run as itself with empty settings; it is host content, never
    /// registered and never on trial.
    Factory {
        /// Content address of the embedded component; hosts with the same bytes agree on it.
        artifact: ContentHash,
    },
}

impl PluginCode {
    /// The registered generation of `plugin` this runs, absent for factory code run as itself.
    pub fn generation(self, plugin: PluginId) -> Option<GenerationCode> {
        match self {
            Self::Generation {
                registration,
                factory,
            } => Some(GenerationCode {
                id: GenerationId {
                    registration,
                    plugin,
                },
                factory,
            }),
            Self::Factory { .. } => None,
        }
    }

    /// The factory code it runs, as itself or with a generation's settings; absent when it runs
    /// what a registered source directory was built into.
    pub fn factory(self) -> Option<ContentHash> {
        match self {
            Self::Generation { factory, .. } => factory,
            Self::Factory { artifact } => Some(artifact),
        }
    }
}

/// A generation as one node runs it: with the bytes of a registered source directory, or with
/// the factory code of a host.
///
/// It is what goes on trial and has a health on a node. A generation that follows the host is
/// another thing to try on each host's factory code, so its standing is kept for each.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct GenerationCode {
    /// The registered generation.
    pub id: GenerationId,
    /// Content address of the factory code it runs with; absent when it runs what a registered
    /// source directory was built into.
    pub factory: Option<ContentHash>,
}

/// A plugin's code, named across plugins: the exact code an invocation used or a plugin runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct CodeRef {
    /// The plugin the code belongs to.
    pub plugin: PluginId,
    /// Which of the plugin's code.
    pub code: PluginCode,
}

impl CodeRef {
    /// The registered generation this runs, absent for factory code run as itself.
    pub fn generation(self) -> Option<GenerationCode> {
        self.code.generation(self.plugin)
    }
}

impl From<GenerationCode> for CodeRef {
    fn from(code: GenerationCode) -> Self {
        Self {
            plugin: code.id.plugin,
            code: PluginCode::Generation {
                registration: code.id.registration,
                factory: code.factory,
            },
        }
    }
}

/// Code linked into the host binary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NativeCode {
    /// Identity of the linked native capability.
    pub name: String,
    /// Version of the linked native crate.
    pub version: String,
}

/// The code behind a tool call: a plugin's, or the host's own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ToolCode {
    /// A plugin's exported tool.
    Plugin(CodeRef),
    /// A tool linked into the host binary.
    Native(NativeCode),
}

impl std::fmt::Display for CapabilityId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}@{}", self.name, self.node)
    }
}
