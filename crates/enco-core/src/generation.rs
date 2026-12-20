use crate::{
    ContentHash, Failure, GenerationCode, GenerationId, NodeRegistrationId, PluginCode, PluginId,
    PluginName, RegistrationId,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Immutable plugin content that one registration brought: settings, the code they run with and
/// where that code came from.
///
/// It is intent, the same on every node; whether it runs well is each node's [`Health`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct GenerationRecord {
    /// The registration that brought it, and its plugin.
    pub id: GenerationId,
    /// Owner-selected plugin configuration and credential names, fixed together with the code.
    pub settings: PluginSettings,
    /// The code the settings run with, and where it came from.
    pub origin: Origin,
}

impl GenerationRecord {
    /// Content address of the component bytes it names; absent when it follows the host, and so
    /// runs the factory code of whichever host it is on.
    pub fn artifact(&self) -> Option<ContentHash> {
        self.origin.artifact()
    }
}

/// The complete `[plugin.<name>]` table. Only `config` is visible to the plugin.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PluginSettings {
    /// Plugin-owned configuration, accepted by its declaration function.
    pub config: serde_json::Value,
    /// Declared credential names mapped to the secrets that fill them, never their values.
    pub secrets: std::collections::BTreeMap<String, crate::SecretName>,
}

impl Default for PluginSettings {
    fn default() -> Self {
        Self {
            config: serde_json::json!({}),
            secrets: std::collections::BTreeMap::new(),
        }
    }
}

/// The code a generation runs with, and where it came from.
///
/// A generation names component bytes only when a registration brought them. One that follows
/// the host names none: each node runs it with its own host's factory code.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Origin {
    /// A source directory the registration chose, built into these bytes.
    Directory {
        /// Content-addressed source tree owned by the store.
        source: ContentHash,
        /// Content address of the SDK the source was built with, as the host that built it gives it.
        sdk: ContentHash,
        /// Content-addressed component bytes built from it.
        artifact: ContentHash,
    },
    /// The host's factory code, which the registration chose to follow with non-empty settings.
    Factory,
    /// New settings for the plugin's registered code: the bytes its registered source directory
    /// was built into, whatever ran on the node that offered them.
    Settings {
        /// The registration that registered the source directory.
        based_on: RegistrationId,
        /// Content address of the bytes it was built into.
        artifact: ContentHash,
    },
    /// New settings for a plugin whose registered code follows the host: each node runs them
    /// with its own host's factory code.
    FactorySettings,
}

impl Origin {
    /// Content address of the component bytes the generation names; absent when it follows the
    /// host.
    pub fn artifact(&self) -> Option<ContentHash> {
        match self {
            Self::Directory { artifact, .. } | Self::Settings { artifact, .. } => Some(*artifact),
            Self::Factory | Self::FactorySettings => None,
        }
    }
}

/// A generation's standing on one node; another node may judge the same content differently.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Health {
    /// Active under observation; not yet eligible as a rollback target.
    Trial,
    /// Eligible to become active or serve as a rollback target.
    Healthy,
    /// Unavailable on this node; registering its bytes again brings a new identity.
    Failed {
        /// The attributable fault that marked it failed.
        failure: Failure,
    },
}

impl Health {
    /// The recorded fault, absent unless failed.
    pub fn failure(&self) -> Option<&Failure> {
        match self {
            Self::Failed { failure } => Some(failure),
            Self::Trial | Self::Healthy => None,
        }
    }
}

/// A committed automatic rollback, also accepted as a Session input when applicable.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RolledBack {
    /// Running plugin name.
    pub plugin: PluginName,
    /// The generation that failed on trial, with the code it ran.
    pub from: GenerationCode,
    /// What runs instead: an earlier generation or factory code; absent when nothing can run.
    pub to: Option<PluginCode>,
    /// Plugin fault which triggered recovery.
    pub failure: Failure,
}

/// An immutable registered configuration document; its registration is its identity.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ConfigGeneration {
    /// Accepted change which produced this generation.
    pub registration: RegistrationId,
    /// Content address of the exact configuration file, including comments.
    pub source: ContentHash,
    /// Complete configuration content; declarations are derived by its owners.
    pub document: serde_json::Value,
}

/// The registered behavior a Round ran with: the active configuration, the configuration of the
/// node it ran on, and each running plugin's code.
///
/// Trial promotion leaves it unchanged; a registration or a rollback that changes what runs
/// changes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveCode {
    /// Registration of the active configuration.
    pub configuration: RegistrationId,
    /// The node's own registration that left its configuration as the Round ran with it; none
    /// while the node registers no configuration of its own.
    pub node_configuration: Option<NodeRegistrationId>,
    /// Code each running plugin uses.
    pub plugins: BTreeMap<PluginId, PluginCode>,
}
