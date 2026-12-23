use crate::{
    Failure, GenerationCode, NodeRegistrationId, PluginCode, PluginId, PluginName, RegistrationId,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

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
