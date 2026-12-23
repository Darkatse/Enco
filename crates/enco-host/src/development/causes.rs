//! One clause per cause, embedded after a colon; the text of a failure is quoted as recorded.
use crate::markdown::{code, path};
use enco_core::{Failure, InstructionsFile, IntentPath, NodeUnit};
use enco_kernel::{
    Cause, ConfigEntry, ENDPOINT_TABLE, LoadError, PLUGIN_SETTINGS_TABLE, PROFILE_TABLE, ToolOwner,
};

pub(crate) fn causes(causes: &[Cause]) -> String {
    causes.iter().map(cause).collect::<Vec<_>>().join("; ")
}

#[expect(clippy::too_many_lines, reason = "one clause per cause")]
fn cause(cause: &Cause) -> String {
    let settings = |plugin: &str| code(&format!("[{}.{plugin}]", PLUGIN_SETTINGS_TABLE.name()));
    let table = |entry: &ConfigEntry| match entry {
        ConfigEntry::Channel { name } => code(&format!("[channel.{name}]")),
        ConfigEntry::Endpoint { endpoint } => {
            code(&format!("[{}.{endpoint}]", ENDPOINT_TABLE.name()))
        }
        ConfigEntry::Composer { profile } => {
            code(&format!("[{}.{profile}].composer", PROFILE_TABLE.name()))
        }
    };
    match cause {
        Cause::Load { plugin, error, .. } => load(plugin, error),
        Cause::Probe {
            plugin, failure, ..
        } => format!(
            "{} failed its self-check: {}",
            code(plugin),
            recorded(failure)
        ),
        Cause::NotLoaded { plugin } => {
            format!("the selected code of {} is not loaded", code(plugin))
        }
        Cause::Secret { plugin, secret } => format!(
            "{} reads the secret {}, which is not open on this node",
            code(plugin),
            code(secret)
        ),
        Cause::ToolConflict { plugin, tool, with } => match with {
            ToolOwner::Host => format!(
                "{} exports the tool {}, which a host tool already has",
                code(plugin),
                code(tool)
            ),
            ToolOwner::Plugins(others) => format!(
                "{} and {} export the same tool {}",
                code(plugin),
                codes(others.iter().map(|other| other.as_str())),
                code(tool)
            ),
        },
        Cause::PluginNotRunning {
            user,
            target,
            plugin,
        } => format!(
            "{} uses {}, which names {}, but no plugin runs under that name",
            code(user),
            table(target),
            code(plugin)
        ),
        Cause::UnknownPlugin { entry, plugin } => format!(
            "{} names {}, and no plugin would be registered under that name",
            table(entry),
            code(plugin)
        ),
        Cause::PluginUnavailable {
            user,
            target,
            plugin,
        } => format!(
            "{} uses {}, whose plugin {} cannot run",
            code(user),
            table(target),
            code(plugin)
        ),
        Cause::UseSecret {
            user,
            target,
            secret,
        } => format!(
            "{} uses {}, which reads the secret {}; it is not open on this node, so no call was made to check the use",
            code(user),
            table(target),
            code(secret)
        ),
        Cause::Use {
            user,
            target,
            failure,
        } => format!(
            "{} cannot use {}: {}",
            code(user),
            table(target),
            recorded(failure)
        ),
        Cause::Table(error) => {
            format!("{}: {}", code(&format!("[{}]", error.table)), error.message)
        }
        Cause::NodeTable(error) => format!(
            "{} in {}: {}",
            code(&format!("[{}]", error.table)),
            path(&IntentPath::Node(NodeUnit::Configuration)),
            error.message
        ),
        Cause::ProfileInUse { profile, sessions } => format!(
            "Sessions {} use {}, now or from a coming Round; it is missing",
            codes(sessions.iter().map(String::as_str)),
            code(&format!("[{}.{profile}]", PROFILE_TABLE.name()))
        ),
        Cause::InstructionsWithoutProfile { profile } => format!(
            "{} holds instructions for the profile {}, and {} is missing",
            code(&InstructionsFile::Profile(profile.clone()).to_string()),
            code(profile),
            code(&format!("[{}.{profile}]", PROFILE_TABLE.name()))
        ),
        Cause::SettingsWithoutPlugin { plugin } => format!(
            "{} holds settings for {}, and no plugin would be registered under that name",
            settings(plugin),
            code(plugin)
        ),
        Cause::NameReserved { name } => format!("the host reserves the name {}", code(name)),
        Cause::NameTaken { name } => format!("another plugin is registered as {}", code(name)),
    }
}

fn load(plugin: &str, error: &LoadError) -> String {
    match error {
        LoadError::Component(reason) => format!("{} cannot be loaded: {reason}", code(plugin)),
        LoadError::Settings(reason) => format!(
            "{} rejects {}: {reason}",
            code(plugin),
            code(&format!("[{}.{plugin}]", PLUGIN_SETTINGS_TABLE.name()))
        ),
        LoadError::Plugin(failure) => format!(
            "{} failed while loading: {}",
            code(plugin),
            recorded(failure)
        ),
    }
}

fn codes<'a>(names: impl Iterator<Item = &'a str>) -> String {
    names.map(code).collect::<Vec<_>>().join(", ")
}

fn recorded(failure: &Failure) -> String {
    format!("{} ({})", failure.message, code(&failure.code))
}
