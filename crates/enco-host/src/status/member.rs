//! What the status of every member says, whatever else the node does.
//!
//! It is the host that runs, the Space as this node sees it, and what the other members said of
//! themselves.
use super::{HostBuild, report::Asked};
use crate::{
    link::{LinkState, RelayState, Unserved},
    store::SpaceStore,
};
use enco_core::{Machine, Member, NodeId};
use enco_kernel::{ControlPlane, StoreError, Unavailable};
use serde::Serialize;
use std::{collections::BTreeMap, path::PathBuf};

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

/// The Space as this node sees it now: the control plane it has applied, and how it stands with the
/// other members.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SpaceView {
    /// This node's identity.
    pub this_node: NodeId,
    /// The Space's control plane as this node has applied it.
    pub control_plane: ControlPlane,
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
        let own = space.own_record(&control_plane)?;
        Ok(Self {
            this_node: own.node,
            unserved: space.unserved(own),
            control_plane,
            relays: space.relays(),
            unavailable: space.unavailable_with(&links)?,
            links,
        })
    }

    /// This node's record.
    pub(super) fn own_record(&self) -> Option<&Member> {
        let mut members = self.control_plane.members.iter();
        members.find(|member| member.node == self.this_node)
    }

    /// Why the control plane takes no command from this node now, when it does not.
    ///
    /// Read from the control plane against `links`, so it agrees with how each node is listed.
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
