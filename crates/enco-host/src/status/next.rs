//! Next steps for the Agent: tool calls with their arguments, fixes it makes itself, and requests
//! to the owner.
//!
//! Each step carries its purpose and the facts it needs, so the renderer only words it.
use crate::development::{
    AgentReason, DevelopmentCall, HistoryPoint, HistoryQuery, Invocation, RenameArguments,
    RewindArguments, ScaffoldArguments,
};
use enco_core::{IntentPath, NodeName, PluginName, ProfileName, RegistrationRef, SecretName};
use enco_kernel::{IntentPart, Unavailable};
use serde::Serialize;
use std::path::PathBuf;

#[cfg(test)]
mod tests;

/// One thing to do next: a tool call, a fix the Agent makes itself, or a request to the owner.
///
/// The purpose of each action is decided with the situation, never inferred by the renderer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "purpose", rename_all = "snake_case")]
pub enum Step {
    /// A tool call, with the arguments to pass.
    Call(CallStep),
    /// Something the Agent fixes itself, such as a file in the home.
    Fix(FixTarget),
    /// Something only the owner can do; the Agent asks for it.
    AskOwner(OwnerAction),
}

/// A suggested tool call, named by the purpose it serves.
///
/// Each purpose describes exactly one effect, and carries the arguments of its call. In JSON,
/// `call` names the purpose, beside the `tool`, `arguments` and `agent_supplies` of `invocation`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallStep {
    /// Read the unregistered changes before registering them.
    Review(HistoryQuery),
    /// Compare two versions, such as the running configuration and the registered one.
    Compare(HistoryQuery),
    /// List registrations, newest first; with a registration, only those older than it.
    List(Option<RegistrationRef>),
    /// Show one registration in full, with its diff from the registration before it in its
    /// scope.
    Show(RegistrationRef),
    /// Register every change in the home as one registration.
    Register,
    /// Register the home after a registered plugin directory or file was deleted, so the
    /// deletion takes effect.
    RegisterRemoval,
    /// Have this node try again to move to the latest registration: an apply that finds nothing
    /// to register does only that.
    CatchUp,
    /// Return paths to the latest registration of their scope, dropping unregistered changes.
    Discard(RewindArguments),
    /// Return a path to the registration whose code or configuration runs.
    KeepRunning(RewindArguments),
    /// Bring deleted plugin directories or files back from a registration that holds them.
    Restore(RewindArguments),
    /// Write an earlier registration's versions back into the home.
    Rewind(RewindArguments),
    /// Return paths to a chosen registration, overwriting their unregistered changes.
    Overwrite(RewindArguments),
    /// Rename the plugin to the name it runs under, so the registered name matches it.
    RecordName {
        /// The registered name.
        name: PluginName,
        /// The name the plugin runs under.
        to: PluginName,
    },
    /// Rename a plugin together with its directory, and register the new name.
    Rename {
        /// The plugin's current name.
        name: PluginName,
        /// The new name.
        to: PluginName,
    },
    /// Take this host's source for a plugin into the home, so a registration of the directory
    /// takes the plugin over from factory code.
    TakeOver {
        /// The plugin whose source to take.
        name: PluginName,
    },
    /// Read the status again, to see the state after a change.
    Recheck,
}

/// What the Agent edits; each target is named by the facts that call for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "target", rename_all = "snake_case")]
pub enum FixTarget {
    /// The plugin's source in `plugins/<name>`.
    Source {
        /// Plugin whose source needs fixing.
        name: PluginName,
    },
    /// The plugin's `[plugin.<name>]` table in `config.toml`.
    PluginSettings {
        /// Plugin whose settings need fixing.
        name: PluginName,
    },
    /// The plugin's source or its `[plugin.<name>]` table, whichever a failure of the two
    /// together comes from.
    SourceOrSettings {
        /// Plugin whose source and settings failed together.
        name: PluginName,
    },
    /// The `[endpoint.<name>]` table in `config.toml`.
    Endpoint {
        /// The endpoint's name.
        name: String,
    },
    /// A table of `config.toml`, such as `[memory]` or `[endpoint.chat]`.
    Table {
        /// Table name without brackets, such as `memory` or `endpoint.chat`.
        name: String,
    },
    /// A table of the node's own configuration, `node/config.toml`.
    NodeTable {
        /// Table name without brackets, such as `env.PATH`.
        name: String,
    },
    /// The variables registered for the processes Enco starts.
    ///
    /// They are `[env]` in `config.toml` for every node, or in `node/config.toml` for this node
    /// alone, whose entries win.
    Environment,
    /// A file or directory in the home that cannot be used as it is.
    Entry {
        /// Path of the file or directory.
        path: PathBuf,
    },
    /// The instructions file of a profile the configuration lacks: the file goes, or the
    /// profile's table is added to `config.toml`.
    ProfileInstructions {
        /// The profile the file is for.
        profile: ProfileName,
    },
    /// A requested plugin name that cannot be used, to replace with another.
    Name {
        /// The name that cannot be used.
        name: PluginName,
    },
    /// References to a plugin name in `config.toml`, to remove.
    References {
        /// The plugin name still referenced.
        name: PluginName,
    },
    /// A repair made with the recovery tools, the only tools offered in safe mode.
    RecoveryTools,
    /// Ignored entries, listed by the refused rewind, that must move out of the paths it writes.
    IgnoredEntries,
    /// A plugin directory to delete from the home.
    RemoveDirectory {
        /// The directory to delete.
        path: IntentPath,
    },
    /// A plugin directory to move back under its registered name.
    MoveDirectory {
        /// Where the directory is now.
        from: IntentPath,
        /// Where it belongs, under the registered name.
        to: IntentPath,
    },
    /// A directory a rewind would write two plugins to; the plugin now there needs a new name.
    SeparateNames {
        /// The directory both plugins would be written to.
        path: IntentPath,
    },
}

/// Something only the owner can do; the Agent asks for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum OwnerAction {
    /// Restart Enco; the Agent cannot restart the process it runs in.
    Restart,
    /// Turn safe mode off with `enco safe-mode off`.
    DisableSafeMode,
    /// Run a host whose factory code for a plugin works; only the owner changes the host.
    FactoryCode {
        /// Plugin whose factory code is at fault.
        name: PluginName,
    },
    /// Run a host that ships factory code for a plugin registered to follow the host; only the
    /// owner changes the host.
    ShipFactoryCode {
        /// Plugin this host ships no factory code for.
        name: PluginName,
    },
    /// Set a secret's value with `enco secret set`; only the owner holds secret values.
    Secret {
        /// The secret to set.
        name: SecretName,
    },
    /// Install the Rust toolchain a plugin's build needs on the machine Enco runs on.
    Toolchain {
        /// Plugin whose build needs it.
        name: PluginName,
    },
    /// Look into a failure of the host itself, which the Agent cannot repair.
    HostFault,
    /// Bring this node back into contact with another node, such as the one that leads the
    /// control plane; the status lists how the link stands with it.
    Reconnect {
        /// The node to reconnect with.
        node: NodeName,
    },
    /// Run Enco builds of one Space version on this node and the node that leads, which now
    /// speak different ones and do not connect.
    SameSpaceVersion {
        /// The node to agree on a version with.
        node: NodeName,
    },
    /// Restart Enco on the node that leads the control plane, where it has stopped; the Agent
    /// acts on this node alone.
    RestartNode {
        /// The node to restart Enco on.
        node: NodeName,
    },
}

/// What the owner does about a control plane that takes no command from this node: restart a
/// stopped voter, or bring this node back into contact with its leader.
pub(crate) fn control_plane_action(unavailable: &Unavailable) -> OwnerAction {
    match unavailable {
        Unavailable::Stopped { .. } => OwnerAction::Restart,
        Unavailable::Unreached { leader } => OwnerAction::Reconnect {
            node: leader.clone(),
        },
        Unavailable::SpaceVersion { leader, .. } => OwnerAction::SameSpaceVersion {
            node: leader.clone(),
        },
    }
}

impl CallStep {
    /// The tool call for this step; `agent_supplies` names the arguments the Agent writes itself.
    pub fn invocation(&self) -> Invocation {
        Invocation::new(match self {
            Self::Review(query) | Self::Compare(query) => DevelopmentCall::History(query.clone()),
            Self::List(before) => DevelopmentCall::History(HistoryQuery::List {
                before: before.clone(),
            }),
            Self::Show(registration) => DevelopmentCall::History(HistoryQuery::Compare {
                from: None,
                to: HistoryPoint::Registration(registration.clone()),
            }),
            Self::Register | Self::RegisterRemoval | Self::CatchUp => DevelopmentCall::apply(),
            Self::Discard(args)
            | Self::KeepRunning(args)
            | Self::Restore(args)
            | Self::Rewind(args)
            | Self::Overwrite(args) => DevelopmentCall::Rewind(args.clone()),
            Self::RecordName { name, to } | Self::Rename { name, to } => {
                DevelopmentCall::Rename(RenameArguments {
                    name: name.clone(),
                    to: to.clone(),
                    reason: AgentReason,
                })
            }
            Self::TakeOver { name } => {
                DevelopmentCall::Scaffold(ScaffoldArguments { name: name.clone() })
            }
            Self::Recheck => return Invocation::status(),
        })
    }

    fn purpose(&self) -> &'static str {
        match self {
            Self::Review(_) => "review",
            Self::Compare(_) => "compare",
            Self::List(_) => "list",
            Self::Show(_) => "show",
            Self::Register => "register",
            Self::RegisterRemoval => "register_removal",
            Self::CatchUp => "catch_up",
            Self::Discard(_) => "discard",
            Self::KeepRunning(_) => "keep_running",
            Self::Restore(_) => "restore",
            Self::Rewind(_) => "rewind",
            Self::Overwrite(_) => "overwrite",
            Self::RecordName { .. } => "record_name",
            Self::Rename { .. } => "rename",
            Self::TakeOver { .. } => "take_over",
            Self::Recheck => "recheck",
        }
    }
}

impl Serialize for CallStep {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct View {
            call: &'static str,
            #[serde(flatten)]
            invocation: Invocation,
        }
        View {
            call: self.purpose(),
            invocation: self.invocation(),
        }
        .serialize(serializer)
    }
}

impl From<CallStep> for Step {
    fn from(call: CallStep) -> Self {
        Self::Call(call)
    }
}

/// The next steps for one situation or failure.
///
/// At most two alternatives; each alternative is performed in order.
#[derive(Clone, Debug, Serialize)]
pub struct Steps {
    /// The steps to take, in order.
    pub first: Vec<Step>,
    /// Steps to take instead of `first`, in order; absent when there is no other choice.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alternative: Option<Vec<Step>>,
}

impl Steps {
    /// Steps to take in order, with no alternative.
    pub(crate) fn sequence(first: Vec<Step>) -> Self {
        Self {
            first,
            alternative: None,
        }
    }

    /// Whether nothing at all is suggested.
    pub(crate) fn is_empty(&self) -> bool {
        self.first.is_empty() && self.alternative.is_none()
    }
}

/// Steps that repair one failure, and whether repeating the failed action is then worthwhile.
pub(crate) struct Repair {
    /// Steps that remove the cause, in order.
    pub(crate) steps: Vec<Step>,
    /// Whether to repeat the failed action after `steps`.
    pub(crate) retry: bool,
}

impl Repair {
    /// No steps; repeating the failed action is all it takes.
    pub(crate) fn retry() -> Self {
        Self {
            steps: Vec::new(),
            retry: true,
        }
    }

    /// These steps, then the failed action again.
    pub(crate) fn then_retry(steps: Vec<Step>) -> Self {
        Self { steps, retry: true }
    }

    /// These steps, without repeating the failed action.
    pub(crate) fn only(steps: Vec<Step>) -> Self {
        Self {
            steps,
            retry: false,
        }
    }

    /// The repair of several failures, deduplicated, retried only when each allows it.
    pub(crate) fn all(repairs: impl IntoIterator<Item = Self>) -> Self {
        let mut combined = Self::retry();
        for repair in repairs {
            for step in repair.steps {
                if !combined.steps.contains(&step) {
                    combined.steps.push(step);
                }
            }
            combined.retry &= repair.retry;
        }
        combined
    }

    /// The steps, then `retry` when this repair allows repeating the failed action.
    ///
    /// This is for an operation, which whoever called it repeats.
    pub(crate) fn followed_by(mut self, retry: Step) -> Vec<Step> {
        if self.retry {
            self.steps.push(retry);
        }
        self.steps
    }

    /// The steps, then what has this node try again where they do not bring that about by
    /// themselves.
    ///
    /// This is for a situation of what the node runs, which no caller repeats. The step that
    /// asks most decides: a change in the home is registered whatever else was repaired, and a
    /// repair without steps leaves only the asking. A repair that a try cannot follow ends with
    /// its own steps.
    pub(crate) fn then_tried(self) -> Vec<Step> {
        if !self.retry {
            return self.steps;
        }
        let after = self.steps.iter().map(Try::after).max();
        let mut steps = self.steps;
        match after.unwrap_or(Try::Asked) {
            Try::ByItself => {}
            Try::Asked => steps.push(CallStep::CatchUp.into()),
            Try::Registered => steps.push(CallStep::Register.into()),
        }
        steps
    }
}

/// What it takes, once a step of a repair is done, for the node to try again.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Try {
    /// Nothing more: the node tries by itself when the step is done.
    ByItself,
    /// The node is asked to, with an apply that finds nothing to register.
    Asked,
    /// The step changed the home, and registering the change takes the node through.
    Registered,
}

impl Try {
    fn after(step: &Step) -> Self {
        match step {
            Step::Fix(_) => Self::Registered,
            // The node tries when its secrets change and when Enco restarts.
            Step::AskOwner(OwnerAction::Secret { .. } | OwnerAction::Restart) => Self::ByItself,
            Step::AskOwner(_) | Step::Call(_) => Self::Asked,
        }
    }
}

/// The repair for a failure attributed to one part of the intent.
pub(crate) fn repair(part: &IntentPart) -> Repair {
    match part {
        IntentPart::Code { plugin } => Repair::then_retry(vec![Step::Fix(FixTarget::Source {
            name: plugin.clone(),
        })]),
        IntentPart::Settings { plugin } => {
            Repair::then_retry(vec![Step::Fix(FixTarget::PluginSettings {
                name: plugin.clone(),
            })])
        }
        IntentPart::Name { name } => {
            Repair::only(vec![Step::Fix(FixTarget::Name { name: name.clone() })])
        }
        IntentPart::References { name } => {
            Repair::then_retry(vec![Step::Fix(FixTarget::References {
                name: name.clone(),
            })])
        }
        IntentPart::Use { target, .. } => Repair::then_retry(vec![Step::Fix(match target {
            enco_kernel::UseRef::Channel { name } => FixTarget::Table {
                name: format!("channel.{name}"),
            },
            enco_kernel::UseRef::Endpoint { endpoint } => FixTarget::Endpoint {
                name: endpoint.clone(),
            },
            enco_kernel::UseRef::Composer { profile } => FixTarget::Table {
                name: format!("{}.{profile}", enco_kernel::PROFILE_TABLE.name()),
            },
        })]),
        IntentPart::Table { table } => Repair::then_retry(vec![Step::Fix(FixTarget::Table {
            name: table.clone(),
        })]),
        IntentPart::NodeTable { table } => {
            Repair::then_retry(vec![Step::Fix(FixTarget::NodeTable {
                name: table.clone(),
            })])
        }
        IntentPart::Factory { plugin } => {
            Repair::only(vec![Step::AskOwner(OwnerAction::FactoryCode {
                name: plugin.clone(),
            })])
        }
        IntentPart::Plugin { .. } => Repair::then_retry(vec![CallStep::Recheck.into()]),
        IntentPart::ProfileInstructions { profile } => {
            Repair::then_retry(vec![Step::Fix(FixTarget::ProfileInstructions {
                profile: profile.clone(),
            })])
        }
        IntentPart::Secret { name } => {
            Repair::then_retry(vec![Step::AskOwner(OwnerAction::Secret {
                name: name.clone(),
            })])
        }
    }
}
