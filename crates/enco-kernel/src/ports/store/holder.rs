//! A tree on its way from one node to another, as the store of either sees it.
use enco_core::*;

/// How a tree came to this node, for a Session whose Log was last written before it did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Arrival {
    /// The node on which the Session's Log was last written, or the Session was created.
    pub from: NodeRef,
    /// Why the tree is here now.
    pub cause: HolderChangeCause,
}

/// What became of a tree that this node asked the control plane to give to another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HolderChangeOutcome {
    /// The other node holds the tree now.
    Changed,
    /// This node holds the tree as before, because its root was archived first.
    RootArchived,
    /// This node holds the tree as before, for this reason.
    Unchanged(RoamFailure),
}
