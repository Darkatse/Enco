//! A node of a Space being out of contact with the rest of it, as the control plane records it and
//! as a Session is told of it.
use crate::{NodeId, NodeRef};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// One time that a node was out of contact with the rest of its Space.
///
/// The record stays once the node is back: it says since when a tree that was taken over had no
/// one, and which absence a Session was told of.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Absence {
    /// Since when nothing was heard from the node, by the clock of the node that noticed.
    pub since: DateTime<Utc>,
    /// When the node was back, by its own clock; none while it is not.
    pub back_at: Option<DateTime<Utc>>,
}

/// Which absence one is: the node that was away, and how many times it had been by then, this one
/// included.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct AbsenceId {
    /// The node that was away.
    pub node: NodeId,
    /// Which of its absences this is, counted from one.
    pub number: u64,
}

/// What a root is told of a node's contact with the rest of the Space.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContactNotice {
    /// The node whose contact changed, under the name it had then.
    pub node: NodeRef,
    /// What became of its contact.
    pub change: ContactChange,
}

/// What became of a node's contact with the rest of the Space.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ContactChange {
    /// It was lost, and has been for so long that the owner may want to know. The other nodes say
    /// so.
    Gone {
        /// Since when nothing was heard from the node.
        since: DateTime<Utc>,
        /// Whether the node only votes, so that no work waits on it.
        only_votes: bool,
    },
    /// It was lost while the root was on the node, which says so itself.
    Lost {
        /// When.
        at: DateTime<Utc>,
    },
    /// It is back, after the root was told that it was lost.
    Back,
}
