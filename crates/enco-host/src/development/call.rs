//! Each development tool has one declaration: its name, description, schema, effect and parser.
use super::{
    AgentReason, ApplyArguments, HISTORY_PAGE_SIZE, HistoryQuery, RenameArguments, RewindArguments,
    ScaffoldArguments,
};
use crate::limits::BUILD_DIAGNOSTICS;
use enco_core::{
    Effect, Failure, REASON_PLACEHOLDER, Reason, SchemaError, ToolSpec, parse_arguments,
};
use enco_kernel::TRIAL_CALLS;
use serde::Serialize;
use serde_json::{Map, Value};

/// Name of the tool that registers every change in the home.
pub const APPLY: &str = "self_apply";
/// Name of the tool that lists registrations and compares versions of the home's files.
pub const HISTORY: &str = "self_history";
/// Name of the tool that writes an earlier registration's files back into the home.
pub const REWIND: &str = "self_rewind";
/// Name of the tool that renames a plugin together with its directory.
pub const RENAME: &str = "plugin_rename";
/// Name of the tool that creates a plugin directory in the home.
pub const SCAFFOLD: &str = "plugin_scaffold";
/// Name of the tool that shows Enco's state and what needs attention.
pub const STATUS: &str = "self_status";

/// A development tool that operates on the home; `self_status` is served separately.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DevelopmentTool {
    /// `self_apply`.
    Apply,
    /// `self_history`.
    History,
    /// `self_rewind`.
    Rewind,
    /// `plugin_rename`.
    Rename,
    /// `plugin_scaffold`.
    Scaffold,
}

/// One parsed call of a development tool.
///
/// Suggestions use `AgentReason` where the Agent writes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum DevelopmentCall<R = Reason> {
    /// A call of `self_apply`.
    Apply(ApplyArguments<R>),
    /// A call of `self_history`.
    History(HistoryQuery),
    /// A call of `self_rewind`.
    Rewind(RewindArguments),
    /// A call of `plugin_rename`.
    Rename(RenameArguments<R>),
    /// A call of `plugin_scaffold`.
    Scaffold(ScaffoldArguments),
}

impl DevelopmentTool {
    /// Every development tool.
    pub const ALL: [Self; 5] = [
        Self::Apply,
        Self::History,
        Self::Rewind,
        Self::Rename,
        Self::Scaffold,
    ];

    /// The name the model calls the tool by.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Apply => APPLY,
            Self::History => HISTORY,
            Self::Rewind => REWIND,
            Self::Rename => RENAME,
            Self::Scaffold => SCAFFOLD,
        }
    }

    /// The tool called `name`, if there is one.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tool| tool.name() == name)
    }

    /// Parse the arguments of a call to this tool.
    ///
    /// Execution uses this parser and no other.
    pub fn parse(self, arguments: Map<String, Value>) -> Result<DevelopmentCall, Failure> {
        match self {
            Self::Apply => parse_arguments(arguments).map(DevelopmentCall::Apply),
            Self::History => parse_arguments(arguments).map(DevelopmentCall::History),
            Self::Rewind => parse_arguments(arguments).map(DevelopmentCall::Rewind),
            Self::Rename => parse_arguments(arguments).map(DevelopmentCall::Rename),
            Self::Scaffold => parse_arguments(arguments).map(DevelopmentCall::Scaffold),
        }
    }

    /// The tool's declaration: its name, description, argument schema and effect.
    pub fn spec(self) -> Result<ToolSpec, SchemaError> {
        let name = self.name();
        match self {
            Self::Apply => ToolSpec::of::<ApplyArguments>(
                name,
                format!(
                    r#"Register all changes in the home. Changed plugin sources are built, and config.toml is validated together with them. The plugins config.toml names have to be there: to delete a plugin, delete its directory together with its [plugin.<name>] table and every other use of it. Standing instructions, AGENTS.md and profiles/<profile>.md, are registered as text, with nothing to build or try; Rounds read the registered text, from the next Round on, and a profile's file needs its profile in config.toml. node/config.toml and node/AGENTS.md belong to this node alone: when they changed, they are registered first, as a registration of their own that is written <node>:<number>, such as mac:3, so the builds already get its variables, and it stands when the registration of the other paths then fails. node/config.toml holds only [env], whose variables win on this node over those of config.toml; node/AGENTS.md is text about this machine. If nothing changed, nothing is registered; a node that does not run the latest registration yet then tries again to move to it, and the result says why when it still cannot. Changed code and settings start on trial and become healthy after their probe and {TRIAL_CALLS} successful calls while they run; if they fail on trial, the plugin is rolled back to what ran before, and the registered source stays as it is: settings registered later go on trial with its code, not with what ran before. Registering config.toml replaces the whole registered document. An unchanged source is built again when its registered code was built with another SDK than this host's and no build here gave the same bytes. A registration is for every node of the Space: each other node moves to it by itself and writes it into its home, except to a path that holds unregistered changes there; {STATUS} lists a node that says it could not. If a path holds unregistered changes and a registration from another node changed it as well, nothing but node/config.toml and node/AGENTS.md is registered, and the result names that registration: write the path back to the latest registration with {REWIND} and "overwrite": true, make the change again, and call again. The result lists each registration, the builds with up to {BUILD_DIAGNOSTICS} compiler diagnostics and the full log path, and the checks that ran. If another change was registered first, nothing is registered; read {STATUS} and call again."#
                ),
                Effect::SideEffect,
            ),
            Self::History => ToolSpec::of::<HistoryQuery>(
                name,
                format!(
                    r#"Read registration history and compare versions of config.toml, the plugin directories, the standing instructions and the paths under node/. A registration written as a number holds the paths every node shares; one written <node>:<number>, such as mac:3, holds node/config.toml and node/AGENTS.md of that node, and only that node reads it.
- {{}} lists the latest {HISTORY_PAGE_SIZE} registrations of both kinds, newest first. For older ones, pass {{"before": <oldest registration shown>}}.
- {{"to": 12}} shows registration 12 and its diff from the registration before it; {{"to": "mac:3"}} does the same among this node's own.
- {{"to": "home"}} shows unregistered changes: the files in the home compared with what is registered.
- {{"from": "home", "to": 11}} shows what rewinding the listed paths to registration 11 would write.
- {{"from": 9, "to": 12}} compares two registrations of one kind; a number and a <node>:<number> hold no path in common.
A result starts with a summary and ends with line diffs. A long result is saved to a file, and the result gives its path."#
                ),
                Effect::ReadOnly,
            ),
            Self::Rewind => ToolSpec::of::<RewindArguments>(
                name,
                format!(
                    r#"Write an earlier registration's version of config.toml, plugin directories, standing instructions or the paths under node/ back into the home. Nothing is registered: review with {HISTORY} {{"to": "home"}}, then call {APPLY}.
- {{"registration": 11}} rewinds every path whose registered version changed after registration 11.
- {{"registration": 11, "paths": ["plugins/web"]}} rewinds only the listed paths.
- {{"registration": 11, "paths": ["plugins/web"], "overwrite": true}} also overwrites unregistered changes in the paths it rewinds. Without "overwrite", a rewind that would overwrite unregistered changes writes nothing, and the result lists them.
- {{"registration": "mac:2"}} rewinds node/config.toml and node/AGENTS.md to that registration of this node's own; a number rewinds only the other paths.
Plugins keep their current names; undo a rename with {RENAME}. A plugin deleted since then comes back under its old name as a new plugin. Ignored files and .git are left untouched even with "overwrite": true."#
                ),
                Effect::Idempotent,
            ),
            Self::Rename => ToolSpec::of::<RenameArguments>(
                name,
                format!(
                    r#"Rename a plugin: register the new name and move plugins/<name> to plugins/<to> in one step. Its history and code stay, and unregistered edits move with the directory, on every node. Factory plugins cannot be renamed, nor can a plugin that the registered config.toml names, in its [plugin.<name>] table or elsewhere: take the name out and call {APPLY} first, and write it back under the new name after the rename. Do not move the directory yourself; {APPLY} then rejects the change."#
                ),
                Effect::SideEffect,
            ),
            Self::Scaffold => ToolSpec::of::<ScaffoldArguments>(
                name,
                format!(
                    r#"Create plugins/<name> for a new tool plugin, with source, Cargo files, ignore rules and a README; for a factory plugin that runs the host's code, such as composer, write the source the host ships instead. Nothing is registered: edit the source, then call {APPLY}. From then on the directory replaces the factory code until it is deleted and applied again."#
                ),
                Effect::SideEffect,
            ),
        }
    }
}

impl<R> DevelopmentCall<R> {
    /// The tool this call is for.
    pub fn tool(&self) -> DevelopmentTool {
        match self {
            Self::Apply(_) => DevelopmentTool::Apply,
            Self::History(_) => DevelopmentTool::History,
            Self::Rewind(_) => DevelopmentTool::Rewind,
            Self::Rename(_) => DevelopmentTool::Rename,
            Self::Scaffold(_) => DevelopmentTool::Scaffold,
        }
    }
}

impl Serialize for AgentReason {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(REASON_PLACEHOLDER)
    }
}
