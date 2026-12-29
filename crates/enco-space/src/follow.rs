//! How a node's copy of what one node writes at a time takes what other nodes tell of it, and lets
//! go of what is no part of its line.
//!
//! A tree of Sessions is written so, and so is the connection of a channel account.
use enco_core::{Binding, CommitPos, NodeId};

/// A commit as one node tells another of it.
///
/// Its number says how many commits come before it, and not which: after a takeover two nodes may
/// each have a commit of their own under one number. So whoever tells of a commit says which one is
/// right before it. Two nodes that have a commit at the same position have the same one, and the
/// same before it, for a hold has one writer who only adds at the end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Told {
    /// Where the commit stands.
    pub pos: CommitPos,
    /// The commit right before it, where whoever tells of it read it; none for the first.
    pub previous: Option<CommitPos>,
}

/// What a node does with a commit that another node tells it of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FollowStep {
    /// Nothing: its copy has the commit or has gone past it, or the node is the holder.
    Pass,
    /// Cut what its copy has after `kept`, if anything, and go on from there.
    GoOn {
        /// The last commit that stays; none when none does. What comes after it in the copy is a
        /// fork: a takeover left it out of the line.
        kept: Option<CommitPos>,
        /// Whether the told commit is the next one. When it is not, others come before it, and the
        /// copy asks for what comes after `kept`.
        is_next: bool,
    },
}

/// What `node`, whose copy of something held as `binding` ends at `last`, does as it is `told` of a
/// commit to it.
///
/// `shared` is the last commit of the copy that does not stand after the one right before the told
/// commit.
pub fn follow(
    node: NodeId,
    binding: Binding,
    last: Option<CommitPos>,
    shared: Option<CommitPos>,
    told: Told,
) -> FollowStep {
    // The holder says how it goes on; what the holder before had left to tell may still be on its
    // way.
    if binding.node == node || last.is_some_and(|last| told.pos <= last) {
        return FollowStep::Pass;
    }
    FollowStep::GoOn {
        kept: shared,
        is_next: shared == told.previous,
    }
}
