//! The Space's control plane as a node sees it: what it has applied, and why commands may not
//! be taken.
use enco_core::*;

/// The Space's control plane as this node has applied it.
///
/// Members that have applied as far hold the same one.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ControlPlane {
    /// The Space's version; a host opens only a Space of the version it speaks.
    pub space: u32,
    /// Index of the last log entry this node applied.
    ///
    /// It also advances at every restart of the leader: it writes an empty entry when it leads
    /// again.
    pub applied: u64,
    /// The latest registration accepted; none before the first.
    pub registration: Option<RegistrationId>,
    /// The Space's members, in node-identity order.
    pub members: Vec<Member>,
    /// The nodes that were removed from the Space, in node-identity order.
    pub removed: Vec<RemovedNode>,
}

/// A node that was removed from the Space, which roots and registrations may still name.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct RemovedNode {
    /// The node's identity.
    pub node: NodeId,
    /// The name it had, which a member may have now.
    pub name: NodeName,
    /// When it was removed.
    pub at: DateTime<Utc>,
    /// The Space secrets that still hold a value it could open, in name order; empty once each
    /// was set anew or removed.
    pub knows: Vec<SecretName>,
}

/// Why the Space's control plane takes no command from this node.
///
/// Meanwhile the Sessions this node holds run on, delegating and archiving their children as
/// before, and registrations of this node's own intent and its local secrets are written.
/// Creating or archiving a root, registering the shared intent, setting a Space secret, having a
/// node join and removing a member fail with the reason this names.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, thiserror::Error)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Unavailable {
    /// This node's replica of the control plane stopped after a failure; it takes and applies
    /// nothing until the host restarts.
    #[error("the control plane has stopped on this node: {reason}; restart Enco")]
    Stopped {
        /// Why it stopped.
        reason: String,
    },
    /// This node does not lead the control plane and is not connected with the member that
    /// does.
    #[error("this node is not connected with {leader}, which leads the control plane")]
    Unreached {
        /// The member that leads.
        leader: NodeName,
    },
    /// The member that leads speaks another Space version, and nodes of different versions do
    /// not connect.
    #[error(
        "{leader}, which leads the control plane, speaks Space version {theirs}; this node speaks {ours}"
    )]
    SpaceVersion {
        /// The member that leads.
        leader: NodeName,
        /// The version this node speaks.
        ours: u32,
        /// The version the leader speaks.
        theirs: u32,
    },
}
