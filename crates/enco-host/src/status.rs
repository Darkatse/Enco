//! Enco's state as `self_status` reports it, and what in it needs attention.
//!
//! Situations and their next steps are typed values derived from the complete state. The
//! application gathers the facts, and `Status::document` writes the text.
mod attention;
mod next;
mod report;
mod secrets;
mod situation;
use crate::{channel::ChannelStatus, development::DevelopmentStatus, link::LinkStanding};
pub(crate) use attention::Runs;
use enco_core::NodeId;
use enco_kernel::Unavailable;
pub use next::{CallStep, FixTarget, OwnerAction, Step, Steps};
pub(crate) use next::{Repair, control_plane_action, repair};
pub use report::{Asked, OtherNodes, REPORT_WAIT, Report, StaysBehind, answer};
pub use secrets::{KeptSecret, MissingSecret, SecretUser, Secrets};
use serde::{Serialize, Serializer};
pub use situation::{Attention, AttentionKind, Divergence, GenerationFailure, Said, StopCause};
use std::{collections::BTreeMap, path::PathBuf};

/// Enco's state now, as `self_status` and `enco status` report it.
///
/// The application assembles this value once for both tools and CLI clients. In JSON, the
/// development facts sit at the top level, beside `node` and the derived `needs_attention`.
pub struct Status {
    /// The three layers of every plugin, of `config.toml` and of each file of standing
    /// instructions, and recent registrations.
    ///
    /// A unit of the node's own intent has two layers: what is registered is what is read.
    pub development: DevelopmentStatus,
    /// This host and what it executes.
    pub node: Node,
}

/// This host: its build, its home, and what it executes.
#[derive(Serialize)]
pub struct Node {
    /// The build running; in JSON its fields sit directly in `node`.
    #[serde(flatten)]
    pub build: HostBuild,
    /// The Enco home directory this host runs from.
    pub home: PathBuf,
    /// Execution state from the kernel, such as safe mode, Sessions and the Scheduler; in JSON
    /// its fields sit directly in `node`.
    #[serde(flatten)]
    pub execution: enco_kernel::Status,
    /// How this node's link stands with each other member of the Space right now, and what
    /// each one it is connected with said of itself.
    ///
    /// In JSON, `links` and `reports` sit directly in `node`.
    #[serde(flatten)]
    pub others: OtherNodes,
    /// Configured channels, such as Telegram, with their health and recent delivery failures.
    pub channels: Vec<ChannelStatus>,
    /// The secrets this node keeps and reads; never their values.
    pub secrets: Secrets,
    /// The variables registered for the processes Enco starts, each as a process is given it,
    /// in name order; never a secret's value.
    pub environment: Vec<enco_kernel::Variable>,
}

/// The host's build: its release version and the commit it was built from.
#[derive(Debug, Clone, Serialize)]
pub struct HostBuild {
    /// Release version of the host, such as `0.1.0`.
    pub version: String,
    /// Git commit the host was built from; a build with uncommitted edits shows the same commit.
    pub revision: String,
}

impl Node {
    /// Why the control plane takes no command from this node now, when it does not.
    ///
    /// It is read from where the store says this node's commands are decided and from the
    /// links of `others`, the one sample of the link this value holds, so it agrees with how
    /// the status lists each node.
    pub fn unavailable(&self) -> Option<Unavailable> {
        crate::store::unavailable(&self.execution.seat, self.others.links())
    }
}

/// The situations in the kernel's execution facts and in how the link stands as `links`, as
/// `Status::attention` derives them.
///
/// They are safe mode, a control plane that takes no command from this node, a stopped
/// Scheduler, and stopped Sessions.
pub(crate) fn execution_attention<'a>(
    node: &'a enco_kernel::Status,
    links: &BTreeMap<NodeId, LinkStanding>,
) -> Vec<Attention<'a>> {
    let mut out = Vec::new();
    attention::execution(node, links, &mut out);
    out
}

impl Status {
    /// Every situation that needs attention now, each with its next steps.
    ///
    /// Situations are derived from the complete value, never cached or appended by callers.
    pub fn attention(&self) -> Vec<Attention<'_>> {
        attention::attention(self)
    }
}

impl Serialize for Status {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct View<'a> {
            #[serde(flatten)]
            development: &'a DevelopmentStatus,
            node: &'a Node,
            needs_attention: Vec<Attention<'a>>,
        }
        View {
            development: &self.development,
            node: &self.node,
            needs_attention: self.attention(),
        }
        .serialize(serializer)
    }
}
