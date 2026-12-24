//! Each cause names the part of the intent it concerns; callers repair from that, never its text.
use super::*;

/// The part of the owner's intent that a cause points to.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "part", rename_all = "snake_case")]
pub enum IntentPart {
    /// The source of a plugin.
    Code {
        /// Plugin whose code is at fault.
        plugin: PluginName,
    },
    /// The `[plugin.<name>]` table of a plugin.
    Settings {
        /// Plugin whose settings are at fault.
        plugin: PluginName,
    },
    /// The source of a plugin or its settings: the two decide its tools together.
    CodeOrSettings {
        /// Plugin whose code or settings are at fault.
        plugin: PluginName,
    },
    /// The source or the settings of plugins that export the same tool, which only one may.
    Tool {
        /// The tool's name.
        name: String,
        /// Every plugin that exports it, in name order.
        plugins: Vec<PluginName>,
    },
    /// A requested plugin name.
    Name {
        /// The name that cannot be used.
        name: PluginName,
    },
    /// A configuration entry that names a plugin, or what it asks of the plugin.
    Entry {
        /// The channel, endpoint or composer entry.
        entry: ConfigEntry,
    },
    /// A top-level configuration table, including a name for named entries.
    Table {
        /// Whose configuration it is in.
        scope: Scope,
        /// Table such as `memory` or `endpoint.chat`.
        table: String,
    },
    /// Code shipped with this host; registration cannot change it.
    Factory {
        /// Plugin whose factory code is at fault.
        plugin: PluginName,
    },
    /// A secret, whose value only the owner sets; the intent holds its name alone.
    Secret {
        /// The secret's name.
        name: SecretName,
    },
    /// A plugin that cannot run; its own status says why.
    Plugin {
        /// The plugin that cannot run, by its current name.
        plugin: PluginName,
    },
    /// The instructions file of a profile, `profiles/<profile>.md`.
    ProfileInstructions {
        /// The profile the file is for.
        profile: ProfileName,
    },
}

/// What a candidate generation changes, which decides the part its failure concerns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Proposed {
    /// Source or a supplied component.
    Code,
    /// New settings for the plugin's registered code.
    Settings,
    /// Code shipped with this host.
    Factory,
}

/// A failure attributed to the part of the intent it concerns.
///
/// Its message is the one text of the failure, wherever it is read: a clause that stands beside
/// those of other causes. A plugin goes by its registered name, under which its directory and its
/// settings are.
#[derive(Debug, Clone, serde::Serialize, thiserror::Error)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Cause {
    /// The candidate could not be loaded with its settings.
    #[error("{}", unloaded(plugin, error))]
    Load {
        /// Plugin whose candidate failed.
        plugin: PluginName,
        /// What the candidate changes.
        candidate: Proposed,
        /// Failure reported while loading.
        error: LoadError,
    },
    /// The loaded candidate failed its local self-check.
    #[error("`{plugin}` failed its self-check: {}", recorded(failure))]
    Probe {
        /// Plugin whose candidate failed.
        plugin: PluginName,
        /// What the candidate changes.
        candidate: Proposed,
        /// Failure returned by the probe.
        failure: Failure,
    },
    /// The selected code is not loaded on this host.
    #[error("the selected code of `{plugin}` is not loaded")]
    NotLoaded {
        /// Plugin without loaded code.
        plugin: PluginName,
    },
    /// A secret the code reads is not open on this node, so the code cannot run here.
    #[error("`{plugin}` reads the secret `{secret}`, which is not open on this node")]
    Secret {
        /// Plugin whose fixed credentials read the secret.
        plugin: PluginName,
        /// The secret that is not open.
        secret: SecretName,
    },
    /// A plugin exports a tool that the host itself provides.
    #[error("`{plugin}` exports the tool `{tool}`, which the host provides")]
    ToolReserved {
        /// Plugin exporting the tool.
        plugin: PluginName,
        /// The host's tool.
        tool: String,
    },
    /// Several plugins export the same tool, and none of them comes before the others.
    #[error("{} export the same tool `{tool}`", names(plugins.iter().map(PluginName::as_str)))]
    ToolConflict {
        /// The tool they export.
        tool: String,
        /// Every plugin that exports it, in name order.
        plugins: Vec<PluginName>,
    },
    /// A configured invocation names a plugin that does not run on this node.
    #[error("`{user}` uses `{target}`, which names `{plugin}`, but no plugin runs under that name")]
    PluginNotRunning {
        /// Configured consumer.
        user: String,
        /// Configuration entry named by that consumer.
        target: ConfigEntry,
        /// Plugin named by the invocation.
        plugin: PluginName,
    },
    /// A configured invocation names a plugin that runs but cannot serve calls.
    #[error("`{user}` uses `{target}`, whose plugin `{plugin}` cannot run")]
    PluginUnavailable {
        /// Configured consumer.
        user: String,
        /// Configuration entry named by that consumer.
        target: ConfigEntry,
        /// Plugin named by the invocation.
        plugin: PluginName,
    },
    /// A new configured invocation cannot be probed: a secret its call reads, the plugin's own
    /// or the endpoint's, is not open on this node, so no call was made.
    #[error(
        "`{user}` uses `{target}`, which reads the secret `{secret}`; it is not open on this node, so no call was made to check the use"
    )]
    UseSecret {
        /// Configured consumer.
        user: String,
        /// Configuration entry named by that consumer.
        target: ConfigEntry,
        /// The first secret the call reads that is not open.
        secret: SecretName,
    },
    /// A configured invocation cannot be served.
    #[error("`{user}` cannot use `{target}`: {}", recorded(failure))]
    Use {
        /// Configured consumer.
        user: String,
        /// Configuration entry named by that consumer.
        target: ConfigEntry,
        /// Interface check or real call failure.
        failure: Failure,
    },
    /// A configuration table cannot be interpreted.
    #[error("`[{}]` in `{}`: {}", error.table, scope.configuration(), error.message)]
    Table {
        /// Whose configuration it is in.
        scope: Scope,
        /// The table, and what cannot be interpreted of it.
        #[serde(flatten)]
        error: SettingsError,
    },
    /// Removing a profile would strand the Sessions that use it, now or from a coming Round.
    #[error(
        "Sessions {} use `[{}.{profile}]`, now or from a coming Round; it is missing",
        names(sessions.iter().map(SessionName::as_str)),
        PROFILE_TABLE.name()
    )]
    ProfileInUse {
        /// Profile missing from the configuration.
        profile: ProfileName,
        /// Names of the Sessions that use it, or whose commands not yet consumed select it.
        sessions: Vec<SessionName>,
    },
    /// A configuration entry names a plugin that the intent does not have.
    #[error("`{entry}` names `{plugin}`, and no plugin would be registered under that name")]
    UnknownPlugin {
        /// The entry, whether or not anything uses it.
        entry: ConfigEntry,
        /// The plugin it names.
        plugin: PluginName,
    },
    /// Instructions are registered for a profile that the configuration does not have.
    #[error(
        "`{}` holds instructions for the profile `{profile}`, and `[{}.{profile}]` is missing",
        InstructionsFile::Profile(.profile.clone()),
        PROFILE_TABLE.name()
    )]
    InstructionsWithoutProfile {
        /// The profile the instructions file names.
        profile: ProfileName,
    },
    /// Settings are for a plugin that the intent does not have.
    #[error(
        "`[{}.{plugin}]` holds settings for `{plugin}`, and no plugin would be registered under that name",
        PLUGIN_SETTINGS_TABLE.name()
    )]
    SettingsWithoutPlugin {
        /// Name in the settings table.
        plugin: PluginName,
    },
    /// The host reserves this name for its factory code.
    #[error("the host reserves the name `{name}`")]
    NameReserved {
        /// Reserved name.
        name: PluginName,
    },
    /// Another plugin has this name: it is registered under it, or runs under it on this node.
    #[error("another plugin already has the name `{name}`")]
    NameTaken {
        /// Taken name.
        name: PluginName,
    },
}

fn unloaded(plugin: &PluginName, error: &LoadError) -> String {
    match error {
        LoadError::Component(reason) => format!("`{plugin}` cannot be loaded: {reason}"),
        LoadError::Settings(reason) => format!(
            "`{plugin}` rejects `[{}.{plugin}]`: {reason}",
            PLUGIN_SETTINGS_TABLE.name()
        ),
        LoadError::Plugin(failure) => {
            format!("`{plugin}` failed while loading: {}", recorded(failure))
        }
    }
}

/// A failure as it was recorded, quoted after a colon.
fn recorded(failure: &Failure) -> String {
    format!("{} (`{}`)", failure.message, failure.code)
}

/// `names` as one phrase: "`a`", "`a` and `b`", or "`a`, `b` and `c`".
fn names<'a>(names: impl Iterator<Item = &'a str>) -> String {
    let names: Vec<_> = names.map(|name| format!("`{name}`")).collect();
    match names.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => names.concat(),
    }
}

impl Cause {
    /// The messages of `causes`, one after another in one clause.
    pub fn joined(causes: &[Self]) -> String {
        let causes: Vec<_> = causes.iter().map(ToString::to_string).collect();
        causes.join("; ")
    }

    /// The part of the intent that must change, or that the owner must provide.
    pub fn part(&self) -> IntentPart {
        match self {
            Self::Load {
                plugin,
                candidate,
                error,
            } => candidate.part(plugin, matches!(error, LoadError::Settings(_))),
            Self::Probe {
                plugin, candidate, ..
            } => candidate.part(plugin, false),
            Self::NotLoaded { plugin } => IntentPart::Code {
                plugin: plugin.clone(),
            },
            Self::ToolReserved { plugin, .. } => IntentPart::CodeOrSettings {
                plugin: plugin.clone(),
            },
            Self::ToolConflict { tool, plugins } => IntentPart::Tool {
                name: tool.clone(),
                plugins: plugins.clone(),
            },
            Self::Secret { secret, .. } | Self::UseSecret { secret, .. } => IntentPart::Secret {
                name: secret.clone(),
            },
            Self::UnknownPlugin { entry, .. }
            | Self::PluginNotRunning { target: entry, .. }
            | Self::Use { target: entry, .. } => IntentPart::Entry {
                entry: entry.clone(),
            },
            Self::Table { scope, error } => IntentPart::Table {
                scope: *scope,
                table: error.table.clone(),
            },
            Self::ProfileInUse { profile, .. } => IntentPart::Table {
                scope: Scope::Space,
                table: format!("{}.{profile}", PROFILE_TABLE.name()),
            },
            Self::InstructionsWithoutProfile { profile } => IntentPart::ProfileInstructions {
                profile: profile.clone(),
            },
            Self::SettingsWithoutPlugin { plugin } => IntentPart::Settings {
                plugin: plugin.clone(),
            },
            Self::NameReserved { name } | Self::NameTaken { name } => {
                IntentPart::Name { name: name.clone() }
            }
            Self::PluginUnavailable { plugin, .. } => IntentPart::Plugin {
                plugin: plugin.clone(),
            },
        }
    }
}

impl Proposed {
    fn part(self, plugin: &PluginName, settings_rejected: bool) -> IntentPart {
        let plugin = plugin.clone();
        match self {
            Self::Settings => IntentPart::Settings { plugin },
            _ if settings_rejected => IntentPart::Settings { plugin },
            Self::Factory => IntentPart::Factory { plugin },
            Self::Code => IntentPart::Code { plugin },
        }
    }
}

/// The failure a caller of an unavailable plugin receives.
pub(super) fn unavailable_failure(causes: &[Cause]) -> Failure {
    Failure {
        code: code::PLUGIN_UNAVAILABLE.into(),
        message: Cause::joined(causes),
        retryable: false,
    }
}
