//! Next steps for the Agent: tool calls with their arguments, fixes it makes itself, and requests
//! to the owner.
//!
//! Each step carries its purpose and the facts it needs, so the renderer only words it.
use crate::development::{HistoryQuery, RewindArguments};
use enco_core::{
    IntentPath, NodeName, PluginName, ProfileName, RegistrationId, RegistrationRef, RelayUrl,
    Scope, SecretName, SessionName,
};
use enco_kernel::{Missing, MissingNode, Unavailable};
use serde::Serialize;
use std::path::PathBuf;

mod development;
mod invocation;
mod repair;
pub(in crate::status) use development::{content_repair, registry_repair};
pub use invocation::{Invocation, SuggestedArguments};
pub(crate) use repair::{Repair, repair};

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
/// Each purpose describes exactly one effect, and carries the facts its call is written from.
/// In JSON, `call` names the purpose, beside the `tool`, `arguments` and `agent_supplies` of
/// `invocation`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallStep {
    /// Read the unregistered changes before registering them: the home against what is
    /// registered.
    Review,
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
    Discard {
        /// The latest registration of the paths' scope.
        registration: RegistrationRef,
        /// The paths whose unregistered changes are dropped.
        paths: Vec<IntentPath>,
    },
    /// Return a path to the registration whose code or configuration runs.
    KeepRunning {
        /// The registration whose code or configuration runs.
        registration: RegistrationId,
        /// The configuration file or plugin directory returned to what runs.
        path: IntentPath,
    },
    /// Bring deleted plugin directories or files back from a registration that holds them.
    Restore {
        /// A registration of the scope that holds the deleted paths.
        registration: RegistrationRef,
        /// The deleted plugin directories or files brought back.
        paths: Vec<IntentPath>,
    },
    /// Write an earlier registration's versions back into the home.
    Rewind(RewindArguments),
    /// Return paths to a chosen registration, overwriting their unregistered changes.
    Overwrite {
        /// The registration whose versions replace the unregistered changes.
        registration: RegistrationRef,
        /// Every path the rewind writes back.
        paths: Vec<IntentPath>,
    },
    /// Rename the plugin to the name it runs under, so the registered name matches it.
    RecordName {
        /// The registered name.
        name: PluginName,
        /// The name the plugin runs under.
        to: PluginName,
    },
    /// Rename a plugin wherever it is named, and register that.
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
    /// Read the status of another node, which lists what to do there.
    NodeStatus {
        /// The node whose status to read.
        node: NodeName,
    },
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
    /// The source or the settings of plugins that export the same tool, so that only one of them
    /// does.
    Tool {
        /// The tool's name.
        name: String,
        /// Every plugin that exports it, in name order.
        plugins: Vec<PluginName>,
    },
    /// The `[endpoint.<name>]` table in `config.toml`.
    Endpoint {
        /// The endpoint's name.
        name: String,
    },
    /// A table of a configuration file, such as `[memory]` or `[endpoint.chat]`.
    Table {
        /// Whose configuration it is in: `config.toml`, or the node's own `node/config.toml`.
        scope: Scope,
        /// Table name without brackets, such as `memory` or `endpoint.chat`.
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
    /// A repair made with the recovery tools, the only tools offered in safe mode.
    RecoveryTools,
    /// Ignored entries, listed by the refused rewind, that must move out of the paths it writes.
    IgnoredEntries,
    /// A plugin directory to delete from the home.
    RemoveDirectory {
        /// The directory to delete.
        path: IntentPath,
    },
    /// A plugin that has the name of a removed one; it needs another name before a rewind can
    /// write the removed one back.
    SeparateNames {
        /// The directory of the plugin that has the name now.
        path: IntentPath,
    },
}

/// Something only the owner can do; the Agent asks for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum OwnerAction {
    /// Restart Enco; the Agent cannot restart the process it runs in.
    Restart,
    /// Repair what is registered, for a node that does not start on it.
    ///
    /// The fix may be registered on any node where Enco starts. A node that has run before takes
    /// it up only with the host it last ran on, since a host has to read what the node runs
    /// before it follows anything.
    RepairRegistered,
    /// Declare this node's relay again with `enco node set --relay`, which issues a certificate
    /// of the relay's key; only the owner changes this node's record.
    SetRelay {
        /// Where the relay runs.
        url: RelayUrl,
    },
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
    /// Replace the values of secrets at the services they are for, then set each anew with
    /// `enco secret set`; only the owner holds secret values.
    ReplaceSecrets {
        /// The secrets whose values to replace, in name order.
        names: Vec<SecretName>,
    },
    /// Install the Rust toolchain a plugin's build needs on the machine Enco runs on.
    Toolchain {
        /// Plugin whose build needs it.
        name: PluginName,
    },
    /// Look into a failure of the host itself, which the Agent cannot repair.
    HostFault,
    /// Bring this node back into contact with another node; the status lists how the link stands
    /// with it.
    Reconnect {
        /// The node to reconnect with.
        node: NodeName,
    },
    /// Bring this node back into contact with enough of several nodes that it misses.
    ReconnectEnough {
        /// The nodes it misses.
        nodes: Vec<NodeName>,
    },
    /// Run Enco builds of one Space version on this node and another one, which now speak different
    /// ones and do not connect.
    SameSpaceVersion {
        /// The node to agree on a version with.
        node: NodeName,
    },
    /// Declare an address or a relay on one of these nodes, so that they reach one another.
    MakeReachable {
        /// The nodes, any one of which will do.
        nodes: Vec<NodeName>,
    },
    /// Bring another node, which every node misses, back into contact with the Space.
    BringBack {
        /// The node that is away, which only its owner can look at.
        node: NodeName,
    },
    /// Take a tree over on a node that can go on with it, which this one cannot.
    TakeOverElsewhere {
        /// The tree's root.
        root: SessionName,
    },
    /// Restart Enco on another node, where the control plane has stopped.
    RestartNode {
        /// The node to restart Enco on.
        node: NodeName,
    },
    /// Read the status on another node, which lists what to do there.
    NodeStatus {
        /// The node to read the status on.
        node: NodeName,
    },
}

/// What the owner does about a control plane that takes no command from this node: restart its
/// stopped replica, or bring back the nodes it misses.
pub(crate) fn control_plane_steps(unavailable: &Unavailable) -> Vec<Step> {
    let missing = match unavailable {
        Unavailable::Stopped { .. } => return vec![Step::AskOwner(OwnerAction::Restart)],
        Unavailable::OutOfReach { missing } => missing,
    };
    let apart = missing
        .iter()
        .filter(|missing| missing.why == Missing::NotConnected);
    let apart: Vec<_> = apart.map(|missing| missing.node.clone()).collect();
    let reconnect = match apart.as_slice() {
        [] => None,
        [node] => Some(OwnerAction::Reconnect { node: node.clone() }),
        _ => Some(OwnerAction::ReconnectEnough { nodes: apart }),
    };
    let others = missing.iter().filter_map(|MissingNode { node, why }| {
        let node = node.clone();
        match why {
            Missing::NotConnected => None,
            Missing::SpaceVersion { .. } => Some(OwnerAction::SameSpaceVersion { node }),
            Missing::Stopped { .. } => Some(OwnerAction::RestartNode { node }),
        }
    });
    let actions = reconnect.into_iter().chain(others);
    actions.map(Step::AskOwner).collect()
}

impl CallStep {
    fn purpose(&self) -> &'static str {
        match self {
            Self::Review => "review",
            Self::Compare(_) => "compare",
            Self::List(_) => "list",
            Self::Show(_) => "show",
            Self::Register => "register",
            Self::RegisterRemoval => "register_removal",
            Self::CatchUp => "catch_up",
            Self::Discard { .. } => "discard",
            Self::KeepRunning { .. } => "keep_running",
            Self::Restore { .. } => "restore",
            Self::Rewind(_) => "rewind",
            Self::Overwrite { .. } => "overwrite",
            Self::RecordName { .. } => "record_name",
            Self::Rename { .. } => "rename",
            Self::TakeOver { .. } => "take_over",
            Self::Recheck => "recheck",
            Self::NodeStatus { .. } => "node_status",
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
            invocation: self.invocation(None),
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

    /// Have the status of `node`, another node, read, for it lists what to do there: by the Agent,
    /// or by the owner when no call of the Agent can name a node.
    pub(crate) fn status_of(node: &NodeName) -> Self {
        let node = node.clone();
        Self {
            first: vec![CallStep::NodeStatus { node: node.clone() }.into()],
            alternative: Some(vec![Step::AskOwner(OwnerAction::NodeStatus { node })]),
        }
    }

    /// Whether nothing at all is suggested.
    pub(crate) fn is_empty(&self) -> bool {
        self.first.is_empty() && self.alternative.is_none()
    }
}
