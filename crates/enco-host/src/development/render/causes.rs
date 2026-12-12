//! One clause per cause, embedded after a colon; the text of a failure is quoted as recorded.
use super::{code, path};
use enco_core::{Failure, InstructionsFile, IntentPath, NodeUnit};
use enco_kernel::{
    Cause, ENDPOINT_TABLE, LoadError, PLUGIN_SETTINGS_TABLE, PROFILE_TABLE, Referrer, ToolOwner,
    UseRef,
};

pub(in crate::development) fn causes(causes: &[Cause]) -> String {
    causes.iter().map(cause).collect::<Vec<_>>().join("; ")
}

#[expect(clippy::too_many_lines, reason = "one clause per cause")]
fn cause(cause: &Cause) -> String {
    let settings = |plugin: &str| code(&format!("[{}.{plugin}]", PLUGIN_SETTINGS_TABLE.name()));
    let target = |reference: &UseRef| match reference {
        UseRef::Channel { name } => code(&format!("[channel.{name}]")),
        UseRef::Endpoint { endpoint } => code(&format!("[{}.{endpoint}]", ENDPOINT_TABLE.name())),
        UseRef::Composer { profile } => {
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
        Cause::UnknownPlugin {
            user,
            target: reference,
            plugin,
        } => format!(
            "{} uses {}, which names {}, but no plugin runs under that name",
            code(user),
            target(reference),
            code(plugin)
        ),
        Cause::PluginUnavailable {
            user,
            target: reference,
            plugin,
        } => format!(
            "{} uses {}, whose plugin {} cannot run",
            code(user),
            target(reference),
            code(plugin)
        ),
        Cause::UseSecret {
            user,
            target: reference,
            secret,
        } => format!(
            "{} uses {}, which reads the secret {}; it is not open on this node, so no call was made to check the use",
            code(user),
            target(reference),
            code(secret)
        ),
        Cause::Use {
            user,
            target: reference,
            failure,
        } => format!(
            "{} cannot use {}: {}",
            code(user),
            target(reference),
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
        Cause::SettingsWithoutPlugin { plugin } => {
            format!("{} names no plugin", settings(plugin))
        }
        Cause::SettingsWithoutCode { plugin } => format!(
            "{} changed, but no code of {} runs to use it",
            settings(plugin),
            code(plugin)
        ),
        Cause::NameReserved { name } => format!("the host reserves the name {}", code(name)),
        Cause::NameTaken { name } => format!("another plugin is registered as {}", code(name)),
        Cause::Referenced { name, by } => format!(
            "{} is still used by {}",
            code(name),
            by.iter()
                .map(|referrer| match referrer {
                    Referrer::User { user } => code(user),
                    Referrer::Settings => settings(name),
                })
                .collect::<Vec<_>>()
                .join(", ")
        ),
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

pub(super) fn recorded(failure: &Failure) -> String {
    format!("{} ({})", failure.message, code(&failure.code))
}
