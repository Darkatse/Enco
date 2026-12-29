//! A tree on its way from one node to another, as the store of either sees it.
use super::Holder;
use enco_core::*;

/// How a tree came to this node, for a Session whose Log was last written before it did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Arrival {
    /// The node on which the Session's Log was last written, or the Session was created.
    pub from: NodeRef,
    /// Why the tree is here now.
    pub cause: ArrivalCause,
}

/// What became of a tree that this node asked the control plane to give to another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HolderChangeOutcome {
    /// This node holds the tree no more: the other does, or one that took it over before.
    HoldEnded,
    /// This node holds the tree as before, because its root was archived first.
    RootArchived,
    /// This node holds the tree as before, for this reason.
    Unchanged(RoamFailure),
}

/// How a tree stands for being taken over by this node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BeforeTakeover {
    /// This node holds it already.
    Here,
    /// The node that holds it is connected with this one and in contact with the control plane, so
    /// the tree can come by itself.
    Connected(NodeName),
    /// It can be taken over, to go on from where this node's copy ends.
    Ready {
        /// The hold that a takeover would end: the one the tree was in as this was asked, before
        /// the copy took what others have.
        held: Epoch,
        /// The node that holds it now, which is not connected or out of contact with the control
        /// plane, or was removed from the Space.
        node: NodeId,
        /// That node as the owner knows it.
        holder: Holder,
        /// The time of the last commit the copy has; none when it has none of the tree.
        until: Option<DateTime<Utc>>,
    },
}
