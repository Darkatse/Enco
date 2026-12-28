//! What the status of every member says, whatever else the node does.
//!
//! It is the host that runs, the Space as this node sees it, and what the other members said of
//! themselves.
use super::{HostBuild, report::Asked};
use crate::{
    link::{LinkState, RelayState, Unserved},
    store::SpaceStore,
};
use enco_core::{Machine, Member, NodeId, RegistrationId};
use enco_kernel::{Contact, RemovedNode, StoreError, Unavailable};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};

/// The host that runs, which stays the same until it stops.
#[derive(Debug, Clone, Serialize)]
pub struct Host {
    /// The build running; in JSON its fields sit directly beside the others.
    #[serde(flatten)]
    pub build: HostBuild,
    /// The Enco home directory it runs from.
    pub home: PathBuf,
    /// The machine it runs on.
    pub machine: Machine,
}

/// The Space as this node sees it now: its nodes and how this one stands with them, and what the
/// control plane has decided.
///
/// The nodes are as the newest records this node has seen have them, which its link goes by. A node
/// that missed some of the log may have them from another member before it has applied as much.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SpaceView {
    /// This node's identity.
    pub this_node: NodeId,
    /// The Space's members, in node-identity order.
    pub members: Vec<Member>,
    /// The members that are to vote on what the control plane decides, as the owner named them.
    pub voters: BTreeSet<NodeId>,
    /// Whether the change to these voters is still under way: until it is complete, those that
    /// voted before are needed as well.
    pub voters_changing: bool,
    /// What the control plane has decided besides, as this node has applied it.
    pub control_plane: ControlPlaneView,
    /// Which nodes are in contact with the control plane, as this node can tell.
    pub contact: Contact,
    /// How this node's link stands with each other member it knows.
    pub links: BTreeMap<NodeId, LinkState>,
    /// How this node stands with the relay each member's record declares, by the member that
    /// runs it.
    pub relays: BTreeMap<NodeId, RelayState>,
    /// What this node's record declares that it does not serve now; absent in JSON when it
    /// serves everything.
    #[serde(skip_serializing_if = "Unserved::is_empty")]
    pub unserved: Unserved,
    /// Why the control plane takes no command from this node now, read against `links`.
    #[serde(skip)]
    unavailable: Option<Unavailable>,
}

/// What the Space's control plane has decided, besides who the Space's nodes are.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ControlPlaneView {
    /// The Space's version.
    pub space: u32,
    /// The latest registration accepted; none before the first.
    pub registration: Option<RegistrationId>,
    /// The nodes that were removed from the Space, in node-identity order.
    pub removed: Vec<RemovedNode>,
}

impl SpaceView {
    /// What the node of `space` sees now.
    pub async fn read(space: &SpaceStore) -> Result<Self, StoreError> {
        Self::with_links(space, space.links()).await
    }

    /// As [`SpaceView::read`], with `links` as the caller sampled them.
    pub(super) async fn with_links(
        space: &SpaceStore,
        links: BTreeMap<NodeId, LinkState>,
    ) -> Result<Self, StoreError> {
        let control_plane = space.control_plane().await?;
        let nodes = space.newest_nodes();
        let this_node = space.member().node;
        let own = nodes.member(this_node);
        Ok(Self {
            this_node,
            unserved: own.map(|own| space.unserved(own)).unwrap_or_default(),
            members: nodes.members.clone(),
            voters: nodes.voters.clone(),
            voters_changing: nodes.voters_changing(),
            control_plane: ControlPlaneView {
                space: control_plane.space,
                registration: control_plane.registration,
                removed: control_plane.removed,
            },
            contact: space.contact().borrow().clone(),
            relays: space.relays(),
            unavailable: space.unavailable_with(&links),
            links,
        })
    }

    /// This node's record; none once the others have removed it, until it learns so and stops.
    pub(super) fn own_record(&self) -> Option<&Member> {
        let mut members = self.members.iter();
        members.find(|member| member.node == self.this_node)
    }

    /// Why the control plane takes no command from this node now, when it does not.
    ///
    /// Read from the same records against `links`, so it agrees with how each node is listed.
    pub fn unavailable(&self) -> Option<&Unavailable> {
        self.unavailable.as_ref()
    }
}

/// What every member's status says.
#[derive(Debug, Serialize)]
pub struct MemberStatus {
    /// The host that runs; in JSON its fields sit directly beside the others.
    #[serde(flatten)]
    pub host: Host,
    /// The Space as this node sees it; in JSON its fields sit directly beside the others.
    #[serde(flatten)]
    pub space: SpaceView,
    /// What each member this node is connected with said of itself when it was asked.
    ///
    /// The members asked are exactly those that `space` shows as connected.
    pub reports: BTreeMap<NodeId, Asked>,
}
