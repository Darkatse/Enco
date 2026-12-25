//! The arguments of the development tools, each one type whose field docs the model reads.
use enco_core::{IntentPath, PluginName, Reason, RegistrationRef};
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
    /// Why this change is registered, in one sentence; history shows it. A call that registers
    /// nothing does not keep it.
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
    /// The registration whose versions are written back: a number for the paths every node
    /// shares, or `<node>:<number>` for `node/config.toml` and `node/README.md`.
    pub registration: RegistrationRef,
    /// The paths to rewind, among those the registration covers; omit to rewind every path whose
    /// registered version changed after it.
    ///
    /// A number covers `config.toml`, `plugins/<name>` with the plugin's current name,
    /// `AGENTS.md` and `profiles/<profile>.md`; `<node>:<number>` covers `node/config.toml` and
    /// `node/README.md`. A file or plugin that did not exist at that registration is removed
    /// from the home.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1))]
    pub paths: Option<Vec<IntentPath>>,
    /// Overwrite unregistered changes in the paths rewound; ignored files and `.git` stay.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub overwrite: bool,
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
    pub(crate) fn path(registration: impl Into<RegistrationRef>, path: IntentPath) -> Self {
        Self {
            registration: registration.into(),
            paths: Some(vec![path]),
            overwrite: false,
        }
    }
}
