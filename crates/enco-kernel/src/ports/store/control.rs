//! The Space's control plane as a node sees it: what it has applied, and why commands may not
//! be taken.
use crate::phrase::name_list;
use enco_core::*;

/// The Space's control plane as this node has applied it.
///
/// Members that have [applied](crate::Store::applied) as much hold the same one.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ControlPlane {
    /// The Space's version; a host opens only a Space of the version it speaks.
    pub space: u32,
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
/// before, and this node's own registrations and secrets are written. Creating or archiving a
/// root, registering the shared intent, setting a Space secret, saving or changing a memory,
/// having a node join, removing a member and changing who votes fail with the reason this names.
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
    /// This node misses nodes that it takes to decide its commands.
    #[error("the control plane is out of reach: {}", why_missing(.missing))]
    OutOfReach {
        /// The nodes it misses, at least one.
        missing: Vec<MissingNode>,
    },
}

/// A node that it takes to decide a command, and that this node cannot count on now.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct MissingNode {
    /// The node's name.
    pub node: NodeName,
    /// Why this node cannot count on it; in JSON its fields sit beside the name.
    #[serde(flatten)]
    pub why: Missing,
}

/// Why a node cannot count on another one to decide a command.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "why", rename_all = "snake_case")]
pub enum Missing {
    /// The two are not connected.
    NotConnected,
    /// The two speak different Space versions, and such nodes do not connect.
    SpaceVersion {
        /// The version this node speaks.
        ours: u32,
        /// The version the other one speaks.
        theirs: u32,
    },
    /// The other one answered that its replica of the control plane has stopped, until its host
    /// restarts.
    Stopped {
        /// Why it stopped.
        reason: String,
    },
}

/// Why this node cannot count on `missing`, as clauses that go on after a colon.
pub fn why_missing(missing: &[MissingNode]) -> String {
    let apart = missing
        .iter()
        .filter(|node| node.why == Missing::NotConnected);
    let apart: Vec<_> = apart.map(|node| &node.node).collect();
    let apart = (!apart.is_empty())
        .then(|| format!("this node is not connected with {}", name_list(apart)));
    let others = missing.iter().filter_map(|MissingNode { node, why }| match why {
        Missing::NotConnected => None,
        Missing::SpaceVersion { ours, theirs } => Some(format!(
            "`{node}` speaks Space version {theirs} and this node speaks {ours}, and nodes of different versions do not connect"
        )),
        Missing::Stopped { reason } => {
            Some(format!("the control plane has stopped on `{node}`: {reason}"))
        }
    });
    let clauses: Vec<_> = apart.into_iter().chain(others).collect();
    clauses.join("; ")
}
