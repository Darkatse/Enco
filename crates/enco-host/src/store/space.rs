//! What every member keeps of its Space, whatever else the node does.
//!
//! It is the node's replica of the control plane, with the content that registrations name, and
//! what the node says to the other members. A node that runs Sessions has a
//! [`FullNodeStore`](super::FullNodeStore) on top of it, in the same database.
use super::{
    BackendResult, CreatedTo, KnownNodes, StoreError,
    consensus::{self, Consensus, Published},
    contact::InContact,
    content::Contents,
    control,
    database::Database,
    exchange::{Exchange, Questions},
    own_lease::OwnLease,
};
use crate::{
    following::Following,
    link::{LinkState, RelayState, Unserved},
    sqlite::Ordered,
};
use enco_core::{CommandId, Member, NodeId};
use enco_kernel::{Contact, ControlPlane, SubmitError};
use enco_space::{Command, CommandBody};
use rusqlite::Connection;
use std::{collections::BTreeMap, sync::Arc, time::Duration};
use tokio::sync::{Mutex, watch};

/// The store of a member of a Space: its database, and its replica of the Space's control plane,
/// whose log and records live there.
pub struct SpaceStore {
    pub(in crate::store) database: Ordered<Database>,
    pub(in crate::store) consensus: Consensus,
    /// What talks with the other members: content this node lacks is fetched through it.
    pub(in crate::store) exchange: Arc<Exchange>,
    pub(in crate::store) published: Published,
    /// When the control plane last confirmed this node.
    pub(in crate::store) lease: Arc<OwnLease>,
    /// Which nodes are in contact, as `watching` tells it.
    pub(in crate::store) in_contact: InContact,
    pub(in crate::store) watching: Following,
    pub(in crate::store) contents: Arc<Contents>,
    /// This node's record in the Space, as it was when the store opened; a node keeps its name.
    pub(in crate::store) member: Member,
    /// What this store's database was created to do: found a Space or join one.
    pub(in crate::store) created_to: CreatedTo,
    /// Held while this node declares something of itself.
    pub(in crate::store) declaring: Mutex<()>,
}

impl SpaceStore {
    /// This node's member record, as it was when the store opened.
    pub fn member(&self) -> &Member {
        &self.member
    }

    /// What this store's database was created to do: found a Space or join one.
    pub fn created_to(&self) -> CreatedTo {
        self.created_to
    }

    /// The Space's control plane as this node has applied it.
    pub async fn control_plane(&self) -> Result<ControlPlane, StoreError> {
        self.database.read(consensus::status).await
    }

    /// This node's own record in `nodes`, which this store gave.
    pub(crate) fn own_record<'a>(&self, nodes: &'a KnownNodes) -> Result<&'a Member, StoreError> {
        nodes
            .member(self.member.node)
            .ok_or_else(|| StoreError::backend("this node is not among the members of its Space"))
    }

    /// Wait until this node knows that it was removed from its Space.
    ///
    /// It learns so from its own log, or from a member that says so over the link. Its store is
    /// then not opened again: every later try fails with
    /// [`OpenStoreError::Removed`](super::OpenStoreError::Removed).
    pub async fn removed(&self) {
        self.published.removed().cancelled().await;
    }

    /// Stop this node's replica, and wait until its tasks have let go of the database.
    ///
    /// Call it last, once everything that writes to the store has stopped. The database can be
    /// opened again as soon as this store is then dropped. Fails when the replica, or an answer to
    /// another member, had panicked, after the same wait.
    pub async fn close(&self) -> Result<(), StoreError> {
        let watched = self.watching.shutdown().await;
        self.consensus.stop().await?;
        watched.backend()
    }

    /// Which nodes of the Space are in contact, as this node can tell now and from now on.
    pub(crate) fn contact(&self) -> watch::Receiver<Contact> {
        self.in_contact.contact.clone()
    }

    /// The records of the Space's nodes as this node has applied them.
    ///
    /// What a command of this node changed is among them once it has been decided here.
    pub(crate) fn applied_nodes(&self) -> Arc<KnownNodes> {
        self.published.applied_nodes().borrow().clone()
    }

    /// The newest records of the Space's nodes that this node has seen, which its link goes by.
    ///
    /// They may be newer than [`Self::applied_nodes`], when another member gave them.
    pub(crate) fn newest_nodes(&self) -> Arc<KnownNodes> {
        self.published.newest_nodes().borrow().clone()
    }

    /// How this node's link stands with each other member now.
    pub(crate) fn links(&self) -> BTreeMap<NodeId, LinkState> {
        self.exchange.links()
    }

    /// How this node stands with the relay each member's record declares, as its link has it.
    pub(crate) fn relays(&self) -> BTreeMap<NodeId, RelayState> {
        self.exchange.relays()
    }

    /// What `own`, this node's record, declares that this node does not serve now, as its link
    /// has it.
    pub(crate) fn unserved(&self, own: &Member) -> Unserved {
        self.exchange.unserved(own)
    }

    /// The members' requests for this node's report, for whoever gives it from now on.
    ///
    /// Whoever gave it before gets no more of them. One that arrives while no one does is turned
    /// away.
    pub(crate) fn report_questions(&self) -> Questions<()> {
        self.exchange.report_questions()
    }

    /// Sample how this node's link stands with each other member, and ask every member the
    /// sample holds as connected for its report, each for at most `wait`.
    ///
    /// Each asked member has an entry: the bytes it answered, or none when it gave none in time.
    pub(crate) async fn ask_reports(
        &self,
        wait: Duration,
    ) -> (
        BTreeMap<NodeId, LinkState>,
        BTreeMap<NodeId, Option<Vec<u8>>>,
    ) {
        self.exchange.ask_reports(wait).await
    }

    /// Have the control plane decide `body` under a new identity; how it was decided, as
    /// `decision` reads a command of its kind.
    pub(in crate::store) async fn decide<T: Send + 'static>(
        &self,
        body: CommandBody,
        decision: impl FnOnce(&Connection, CommandId) -> Result<T, StoreError> + Send + 'static,
    ) -> Result<T, SubmitError> {
        self.decide_as(CommandId::new(), body, decision).await
    }

    /// As [`Self::decide`], under the identity `id`, which the sender derived from the
    /// request's cause: sent again, the command reads its first decision.
    pub(in crate::store) async fn decide_as<T: Send + 'static>(
        &self,
        id: CommandId,
        body: CommandBody,
        decision: impl FnOnce(&Connection, CommandId) -> Result<T, StoreError> + Send + 'static,
    ) -> Result<T, SubmitError> {
        self.consensus.submit(Command { id, body }).await?;
        Ok(self
            .database
            .read(move |connection| decision(connection, id))
            .await?)
    }

    /// How the command `id` was decided, as `decision` reads a command of its kind; none when no
    /// decision on it is known here.
    ///
    /// It hands over nothing: whoever finds work cut off learns from it what became of the command
    /// that the work may have handed over.
    pub(in crate::store) async fn decided<T: Send + 'static>(
        &self,
        id: CommandId,
        decision: impl FnOnce(&Connection, CommandId) -> Result<T, StoreError> + Send + 'static,
    ) -> Result<Option<T>, StoreError> {
        let read = move |connection: &Connection| {
            let decided = control::is_decided(connection, id)?;
            decided.then(|| decision(connection, id)).transpose()
        };
        self.database.read(read).await
    }
}
