//! This node's replica in the Space's Raft group, which puts the commands to the control plane
//! in one order.
//!
//! Its log and state live in the store's database, and applying what it commits is the
//! transaction that writes the control plane's tables. The members the owner named vote, and elect
//! one of them to put the commands in order; every other member learns the log from it over the
//! link. Which one that is changes by itself, and is no one's concern outside this module.
mod confirming;
mod leading;
mod log;
mod machine;
mod network;
mod noticing;
mod published;
mod quorums;
mod recorder;
mod replica;
mod shapes;
mod standing;
mod submit;
#[cfg(test)]
mod tests;
mod wire;

use super::{
    BackendResult, Database, FoundedError,
    content::Contents,
    control,
    database::{self, CreatedTo, JoinAs},
    exchange::{Exchange, Serving},
    own_lease::OwnLease,
};
use crate::{following::Following, link::LinkState, sqlite::Ordered};
use enco_core::NodeId;
use enco_kernel::{ControlPlane, RemovedNode, StoreError, SubmitError, Unavailable};
use enco_space::{Command, MemberRecord, MemberState, SPACE_VERSION};
use leading::Leading;
use log::Log;
use machine::Machine;
use network::Answerer;
use openraft::{
    EmptyNode,
    type_config::alias::{EntryOf, LogIdOf, StoredMembershipOf, VoteOf},
};
pub use published::KnownNodes;
pub(super) use published::{AccountRecords, AppliedSpace, Published};
pub use quorums::Quorums;
use recorder::{Proposal, Recorder};
use replica::Replica;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fmt, io, sync::Arc};
use submit::Submitter;
use tokio_util::sync::{CancellationToken, DropGuard};
pub(super) use wire::COMMAND_MAX_BYTES;

/// A replica in the Space's Raft group: its node, and which of the node's joins it began with.
///
/// A node that leaves and joins again holds another replica, so one that lost its log never
/// answers for the one that had it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub(super) struct ReplicaId {
    node: NodeId,
    joined: u32,
}

impl ReplicaId {
    /// The replica of `node`. A removed node does not join again, so each is in its first join.
    fn of(node: NodeId) -> Self {
        Self { node, joined: 1 }
    }
}

impl fmt::Display for ReplicaId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}#{}", self.node, self.joined)
    }
}

openraft::declare_raft_types!(
    /// The types of the Space's Raft group: its entries carry commands to the control plane, and
    /// a command's decision is read from the database, not from the reply.
    pub(super) TypeConfig: D = Proposal, R = (), NodeId = ReplicaId, Node = EmptyNode
);

type Entry = EntryOf<TypeConfig>;
type LogId = LogIdOf<TypeConfig>;
type Vote = VoteOf<TypeConfig>;
type StoredMembership = StoredMembershipOf<TypeConfig>;

/// This node's replica, running, with the tasks around it.
pub(super) struct Consensus {
    replica: Replica,
    /// Does what falls to the replica that leads, whenever this one does.
    leading: Following,
    /// Has members that went silent recorded as absent, whenever this one leads.
    noticing: Following,
    /// Has the control plane confirm this node, and asks the other members what it missed while it
    /// does not.
    confirming: Following,
    submitter: Arc<Submitter>,
    database: Ordered<Database>,
    /// The running tasks that answer the other members, owned by this replica.
    serving: Serving,
    /// Cancelled once no task of the replica holds its storage any more.
    released: CancellationToken,
}

impl Consensus {
    /// Start `node`'s replica over `database`, created to do `created_to`; it reaches the other
    /// members through `exchange` and tells `published` what it applies.
    ///
    /// From then on, until it stops, `exchange` hands it the log the leader sends and the other
    /// members' questions, and tells it when a member says that this node was removed from the
    /// Space.
    ///
    /// The replica of a database created to found a Space forms the Raft group by itself when the
    /// group does not exist. One that votes alone, whoever founded the Space, is a majority by
    /// itself: this returns once the database reflects everything decided before, so what the
    /// caller reads next is current. Every other replica waits for no member: the database may lag
    /// behind what the Space has decided, and catches up as the log reaches it.
    ///
    /// `published` was read from `database`: reading it refused a Space founded at another
    /// version than this host speaks, so no replica writes over one.
    pub(super) async fn start(
        database: &Ordered<Database>,
        node: NodeId,
        created_to: CreatedTo,
        exchange: Arc<Exchange>,
        published: Published,
        contents: Arc<Contents>,
        lease: Arc<OwnLease>,
    ) -> Result<Self, StoreError> {
        let witness = created_to == CreatedTo::Join(JoinAs::Witness);
        let record = database
            .run(|database| control::load(&mut database.connection))
            .await
            .backend()??;
        let (storage, released) = Storage::over(database.clone());
        let replica = Replica::new(
            node,
            witness,
            Arc::clone(&exchange),
            published.clone(),
            Log::new(storage.clone()),
            Machine::new(storage, published.clone(), record),
            Arc::clone(&lease),
        )
        .await?;
        // A replica that cannot begin is stopped, and lets go of the database, before the
        // failure is returned; that failure is the one told.
        if let Err(error) = replica.begin(created_to).await {
            let _ = replica.raft.try_shutdown().await;
            released.cancelled().await;
            return Err(error);
        }
        let recorder = Arc::new(Recorder::new(
            replica.clone(),
            database.clone(),
            Arc::clone(&contents),
        ));
        let submitter = Arc::new(Submitter::new(
            replica.clone(),
            Arc::clone(&recorder),
            database.clone(),
            contents,
        ));
        let answerer = Arc::new(Answerer::new(replica.clone(), recorder));
        let appending = Arc::clone(&answerer);
        let removed = published.removed().clone();
        let serving = exchange.serve(
            move |body| {
                let answerer = Arc::clone(&appending);
                async move { answerer.append(&body).await }
            },
            move |body| {
                let answerer = Arc::clone(&answerer);
                async move { answerer.answer(&body).await }
            },
            record_removal(database.clone(), removed),
        );
        Ok(Self {
            leading: Leading::start(replica.clone()),
            noticing: noticing::start(replica.clone(), Arc::clone(&submitter)),
            confirming: confirming::start(replica.clone(), Arc::clone(&submitter)),
            replica,
            submitter,
            database: database.clone(),
            serving,
            released,
        })
    }

    /// Have the control plane decide `command`, as [`Submitter::submit`] says.
    pub(super) async fn submit(&self, command: Command) -> Result<(), SubmitError> {
        self.submitter.submit(command).await
    }

    /// Why the replica stopped, when it has, as [`Replica::stopped`] says.
    pub(super) fn stopped(&self) -> Option<String> {
        self.replica.stopped()
    }

    /// Wait until the replica has ended by itself; why it stopped.
    pub(super) async fn ended(&self) -> String {
        self.replica.ended().await
    }

    /// Stop the exchange and the replica, and wait until both have ended and let go of the
    /// database.
    ///
    /// openraft joins only the replica's main task; the task that applies entries ends after it.
    /// Fails when the replica or an answer of the exchange had panicked, after the same wait.
    pub(super) async fn stop(&self) -> Result<(), StoreError> {
        let serving_stopped = self.serving.stop().await;
        let leading_stopped = self.leading.shutdown().await;
        let noticing_stopped = self.noticing.shutdown().await;
        let confirming_stopped = self.confirming.shutdown().await;
        let joined = self.replica.raft.try_shutdown().await;
        self.released.cancelled().await;
        // An operation whose caller stopped waiting, as an answer given up does, still runs to its
        // end: the next in the queue starts after it.
        self.database.run(|_| ()).await.backend()?;
        joined.backend()?;
        leading_stopped.backend()?;
        noticing_stopped.backend()?;
        confirming_stopped.backend()?;
        serving_stopped
    }
}

/// Record that this node was removed from the Space, as a member said, and tell those who wait
/// for it on `removed`.
///
/// They are told as well when the database does not take the record: the node stops all the
/// same. Started again, it runs until it next connects with a member, which tells it again.
async fn record_removal(database: Ordered<Database>, removed: CancellationToken) {
    let record = |database: &mut Database| database::record_removal(&database.connection);
    if let Err(error) = database.write(record).await {
        tracing::error!(%error, "this node's removal from its Space was not recorded");
    }
    removed.cancel();
}

/// The control plane as the database holds it.
///
/// An open store's Space is founded, so a database that has applied no founding is a fault.
pub(super) fn status(connection: &Connection) -> Result<ControlPlane, StoreError> {
    let records = control::founded_records(connection).map_err(FoundedError::into_store)?;
    let Some(records) = records else {
        return Err(StoreError::backend(
            "the store is open and its Space is not founded",
        ));
    };
    let secrets = control::secrets::read(connection)?;
    let (mut members, mut removed) = (Vec::new(), Vec::new());
    for MemberRecord { member, state, .. } in records {
        match state {
            MemberState::Voting | MemberState::Following => members.push(member),
            MemberState::Removed(removal) => removed.push(RemovedNode {
                node: member.node,
                name: member.name,
                at: removal.at,
                knows: removal.still_known(&secrets).cloned().collect(),
            }),
        }
    }
    Ok(ControlPlane {
        space: SPACE_VERSION.0,
        registration: control::registrations::latest(connection)?,
        members,
        removed,
    })
}

impl super::SpaceStore {
    /// Why the control plane takes no command from this node now; none while it takes them.
    ///
    /// It says how things stand now. A command waits a while for them to change, as when the voters
    /// are electing another leader.
    pub fn unavailable(&self) -> Option<Unavailable> {
        self.unavailable_with(&self.links())
    }

    /// Why the control plane takes no command from this node, read against `links`, a sample of
    /// how the link stands that the caller shows beside it.
    pub(crate) fn unavailable_with(
        &self,
        links: &BTreeMap<NodeId, LinkState>,
    ) -> Option<Unavailable> {
        self.consensus.replica.unavailable(links)
    }

    /// Why this node's replica of the control plane stopped, when it has.
    ///
    /// A stopped replica applies nothing more until the host restarts, so the node learns of no
    /// later registration or memory.
    pub(crate) fn control_plane_stopped(&self) -> Option<String> {
        self.consensus.stopped()
    }
}

/// What each task of the replica holds of the store: its database, and a share of the guard
/// whose end tells [`Consensus::stop`] that all of them are gone.
#[derive(Clone)]
struct Storage {
    database: Ordered<Database>,
    // Declared after `database`: the last holder lets go of the database before it says so.
    _held: Arc<DropGuard>,
}

impl Storage {
    /// The storage over `database`, and the token cancelled once nothing holds it any more.
    fn over(database: Ordered<Database>) -> (Self, CancellationToken) {
        let released = CancellationToken::new();
        let storage = Self {
            database,
            _held: Arc::new(released.clone().drop_guard()),
        };
        (storage, released)
    }

    /// Run one storage call of the replica in the database's order.
    async fn run<T: Send + 'static>(
        &self,
        call: impl FnOnce(&mut Database) -> Result<T, StoreError> + Send + 'static,
    ) -> io::Result<T> {
        self.database
            .run(call)
            .await
            .map_err(io::Error::other)?
            .map_err(io::Error::other)
    }
}
