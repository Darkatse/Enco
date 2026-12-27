//! How the root of a tree is told of a fork: what a node wrote to the tree beyond where another
//! node took it over.
use crate::{ContentHash, EntryBody, Event, TreeCommit};
use serde::{Deserialize, Serialize};

/// What a node tells the root that it had done in the tree, which the node that took the tree over
/// had not received.
///
/// The commits of a tree are one line. The node that took the tree over goes on from the last
/// commit it had, so whatever the node before had written after that is a fork, and no part of the
/// line. It leaves the Logs there, and the root gets this in an input.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForkNotice {
    /// What was done, one thing on a line, in words that speak to the root; it names no node
    /// but those that ran a call for another.
    pub text: String,
    /// Whether child Sessions did some of it.
    pub by_children: bool,
    /// All of it, as that node had it.
    pub record: ForkRecord,
}

/// What a node did in a fork and what was still to be read there, kept as content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForkRecord {
    /// The blob that holds the [`ForkItem`]s, one on a line: the commits in order, then the inputs.
    pub items: ContentHash,
    /// The blobs these name, which go wherever they go.
    pub named: Vec<ContentHash>,
}

/// One thing that left a tree with a fork, whole.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ForkItem {
    /// A commit that the node made to the tree.
    Commit(TreeCommit),
    /// An input that waited at the node and points into the fork, so that no Session takes it.
    Unread(Box<Event>),
}

impl ForkItem {
    /// The recorded blobs it names.
    pub fn blobs(&self) -> Vec<ContentHash> {
        match self {
            Self::Commit(commit) => commit.change.facts().flat_map(EntryBody::blobs).collect(),
            Self::Unread(event) => event.blobs(),
        }
    }
}
