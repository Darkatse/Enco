//! The arguments of the development tools, each one type whose field docs the model reads.
use enco_core::{IntentPath, PluginName, Reason, RegistrationId};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A suggested call's reason, which the Agent writes.
///
/// It serializes as the placeholder that reason parsing rejects, so a suggestion copied unchanged
/// cannot register.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AgentReason;

/// The arguments of `self_apply`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ApplyArguments<R = Reason> {
    /// Why this change is registered, in one sentence; history shows it.
    pub reason: R,
}

/// The arguments of `plugin_rename`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RenameArguments<R = Reason> {
    /// The plugin's current name.
    pub name: PluginName,
    /// The new name.
    #[schemars(description = format!("The new name: {}.", PluginName::RULE))]
    pub to: PluginName,
    /// Why the plugin is renamed, in one sentence; history shows it.
    pub reason: R,
}

/// The arguments of `self_rewind`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RewindArguments {
    /// The registration whose versions are written back.
    pub registration: RegistrationId,
    /// The paths to rewind: `config.toml`, `plugins/<name>` with the plugin's current name,
    /// `AGENTS.md` or `profiles/<profile>.md`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paths: Option<Vec<IntentPath>>,
}

/// The arguments of `plugin_scaffold`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScaffoldArguments {
    /// The new plugin's name, or the name of a factory plugin whose source to take.
    #[schemars(description = format!("The new plugin's name, or a factory plugin's name to take its source: {}.", PluginName::RULE))]
    pub name: PluginName,
}

impl RewindArguments {
    pub(crate) fn path(registration: RegistrationId, path: IntentPath) -> Self {
        Self {
            registration,
            paths: Some(vec![path]),
        }
    }
}
