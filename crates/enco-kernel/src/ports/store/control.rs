//! The Space's control plane as a node sees it: what it has applied, where its commands are
//! decided, and why they may not be taken.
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
    /// It also advances at every restart: the voter writes an empty entry when it leads again.
    pub applied: u64,
    /// The latest registration accepted; none before the first.
    pub registration: Option<RegistrationId>,
    /// The Space's members, in node-identity order.
    pub members: Vec<Member>,
}

/// Where a command of this node to the Space's control plane is decided now.
///
/// It is this node's own, and differs between members that hold the same control plane. The
/// store knows it by itself. Whether a command handed to the member that leads gets there is
/// for the link to say, and both together give [`Unavailable`].
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Seat {
    /// This node's voter stopped after a failure; it takes and applies nothing until the host
    /// restarts.
    Stopped {
        /// Why it stopped.
        reason: String,
    },
    /// This node leads the control plane: its commands are decided here.
    Leads,
    /// Another member leads: this node hands its commands to it over the link.
    Follows {
        /// The member that leads.
        leader: Leader,
    },
}

/// The member that leads the Space's control plane.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Leader {
    /// The node, by the identity the link reaches it under.
    pub node: NodeId,
    /// Its name in the Space, which failures and the status call it by.
    pub name: NodeName,
}

/// Why the Space's control plane takes no command from this node.
///
/// Meanwhile the Sessions this node holds run on, delegating and archiving their children as
/// before, and registrations of this node's own intent and its local secrets are written.
/// Creating or archiving a root, registering the shared intent, setting a Space secret and
/// having a node join fail with the reason this names.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, thiserror::Error)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Unavailable {
    /// This node's voter stopped after a failure; it takes and applies nothing until the host
    /// restarts.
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
