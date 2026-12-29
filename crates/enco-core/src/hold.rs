//! Holding something that one node writes at a time, and where each commit to it stands.
//!
//! Two things are held: a tree of Sessions, by its root, and a channel account.
use crate::NodeId;
use serde::{Deserialize, Serialize};

/// Which hold of a tree or a channel account: its first is one, and the next begins each time a
/// node comes to hold it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Epoch(pub u64);

/// Who holds a tree or a channel account: the node that alone commits to it, and which hold of it
/// this is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Binding {
    /// The node that holds it.
    pub node: NodeId,
    /// Which hold this is, which the position of every commit made in it carries.
    pub epoch: Epoch,
}

impl Binding {
    /// The first hold, by `node`.
    pub fn first(node: NodeId) -> Self {
        Self {
            node,
            epoch: Epoch(1),
        }
    }

    /// The hold that follows this one, by `node`.
    pub fn next(self, node: NodeId) -> Self {
        Self {
            node,
            epoch: Epoch(self.epoch.0 + 1),
        }
    }
}

/// Where a commit stands among those to its tree or its channel account: they are numbered from one
/// on, without a gap and on through every hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct CommitPos {
    /// The hold in which the commit was made.
    pub epoch: Epoch,
    /// The commit's number.
    pub number: u64,
}

impl CommitPos {
    /// Where the commit after the one at `last` stands, or the first one, when it is made in the
    /// hold `epoch`.
    pub fn after(last: Option<Self>, epoch: Epoch) -> Self {
        Self {
            epoch,
            number: last.map_or(1, |last| last.number + 1),
        }
    }

    /// As far as the commit right before this one may stand; that one may be of an earlier hold.
    pub fn before(self) -> Self {
        Self {
            number: self.number - 1,
            ..self
        }
    }
}
