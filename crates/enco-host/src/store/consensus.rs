//! This node's replica in the Space's Raft group, which puts the commands to the control plane
//! in one order.
//!
//! Its log and state live in the store's database, and applying what it commits is the
//! transaction that writes the control plane's tables. The founder alone votes, and so leads;
//! every other member learns the log from it over the link.
mod group;
mod log;
mod machine;
mod network;
mod published;
mod shapes;
mod submit;
#[cfg(test)]
mod tests;
mod wire;

use super::{
    BackendResult, Database, FoundedError,
    content::Contents,
    control,
    database::{self, CreatedTo},
    exchange::{Exchange, Serving},
};
use crate::{link::LinkState, sqlite::Ordered};
use enco_core::{CommandId, NodeId, NodeName, NodeRef};
use enco_kernel::{ControlError, ControlPlane, RemovedNode, StoreError, SubmitError, Unavailable};
use enco_space::{Command, CommandBody, MemberRecord, MemberState, SPACE_VERSION};
use group::Alignment;
use log::Log;
use machine::Machine;
use network::Answerer;
use openraft::{
    Config, EmptyNode, Raft, RaftMetrics, SnapshotPolicy,
    type_config::{
        alias::{EntryOf, LogIdOf, StoredMembershipOf, VoteOf},
        async_runtime::WatchReceiver,
    },
};
pub use published::KnownNodes;
pub(super) use published::{AppliedSpace, Published};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fmt, io, sync::Arc};
use submit::Admission;
use submit::{Seat, unavailable};
use tokio::sync::watch;
use tokio_util::sync::{CancellationToken, DropGuard};
pub(super) use wire::COMMAND_MAX_BYTES;

/// How often the leader tells every other member how far the log is committed, in milliseconds.
///
/// A member applies only what it was told is committed, and does not keep that: one that stopped
/// before it applied the last entries learns it anew from this, not from the next command.
const HEARTBEAT_INTERVAL_MS: u64 = 5_000;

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

/// A command as the data of a log entry. openraft names an entry's data in its traces, and a
/// command is named by its identity.
#[derive(Debug, Clone)]
pub(super) struct Proposal(Command);

impl fmt::Display for Proposal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "command {}", self.0.id)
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

/// This node's replica, running.
pub(super) struct Consensus {
    raft: Raft<TypeConfig, Machine>,
    /// Keeps the Raft group in step with the Space's members while this replica leads.
    alignment: Arc<Alignment>,
    database: Ordered<Database>,
    /// This node's content: a registration goes on only while it holds what the registration
    /// names, and what the leader lacks is brought from here.
    contents: Arc<Contents>,
    /// What reaches the other members: the replica's requests go out through it, and it hands
    /// the replica what the others send it.
    exchange: Arc<Exchange>,
    /// The running inbound answering tasks started on `exchange`, owned by this replica.
    serving: Serving,
    /// How far the replica has applied, as it publishes it.
    applied: watch::Receiver<Option<u64>>,
    /// Cancelled once no task of the replica holds its storage any more.
    released: CancellationToken,
}

impl Consensus {
    /// Start `node`'s replica over `database`, created to do `created_to`; it reaches the other
    /// members through `exchange` and tells `published` what it applies.
    ///
    /// From then on, until it stops, `exchange` hands it the log the leader sends and the
    /// commands the other members hand this node, and tells it when a member says that this node
    /// was removed from the Space.
    ///
    /// Either replica has published what its storage holds when this returns, so where a
    /// command is decided is read from the stored vote from then on. The replica of a database
    /// created to found a Space forms the Raft group by itself when the group does not exist,
    /// and this returns once it leads, the database reflects everything committed before and
    /// the Raft group is in step with the members, so what the caller reads next is current.
    /// The replica of a database created to join one waits for no other member: it takes the
    /// log from the leader as that reaches it, and the database may lag behind what the Space
    /// has decided.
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
    ) -> Result<Self, StoreError> {
        let replica = ReplicaId::of(node);
        // Nothing but a test takes a snapshot, and the log is never purged. The election
        // timeouts only have to exceed the heartbeat interval: a voter alone in its group elects
        // itself without waiting for them.
        let config = Config {
            heartbeat_interval: HEARTBEAT_INTERVAL_MS,
            election_timeout_min: 2 * HEARTBEAT_INTERVAL_MS,
            election_timeout_max: 3 * HEARTBEAT_INTERVAL_MS,
            snapshot_policy: SnapshotPolicy::Never,
            ..Config::default()
        };
        let nodes = exchange.nodes();
        let record = database
            .run(|database| control::load(&mut database.connection))
            .await
            .backend()??;
        let (storage, released) = Storage::over(database.clone());
        let raft = Raft::new(
            replica.clone(),
            Arc::new(config.validate().backend()?),
            network::Members::over(Arc::clone(&exchange)),
            Log::new(storage.clone()),
            Machine::new(storage, published.clone(), record),
        )
        .await
        .backend()?;
        let alignment = Arc::new(Alignment::new(raft.clone(), nodes));
        // The replica answers only once it has published what its storage holds, and `seat`
        // reads what it publishes: asked before that, it would find no vote and so no leader.
        let started: Result<(), StoreError> = async {
            let initialized = raft.is_initialized().await.backend()?;
            if created_to == CreatedTo::Found {
                if !initialized {
                    raft.initialize(BTreeMap::from([(replica, EmptyNode {})]))
                        .await
                        .backend()?;
                }
                raft.wait_for_recovery(None).await.backend()?;
                alignment.at_start().await?;
            }
            Ok(())
        }
        .await;
        // A replica that cannot start is stopped, and lets go of the database, before the
        // failure is returned; that failure is the one told.
        if let Err(error) = started {
            let _ = raft.try_shutdown().await;
            released.cancelled().await;
            return Err(error);
        }
        let answerer = Arc::new(Answerer::new(
            raft.clone(),
            Arc::clone(&alignment),
            database.clone(),
            contents.clone(),
        ));
        let appending = Arc::clone(&answerer);
        let removed = published.removed().clone();
        let serving = exchange.serve(
            move |body| {
                let answerer = Arc::clone(&appending);
                async move { answerer.append(&body).await }
            },
            move |body| {
                let answerer = Arc::clone(&answerer);
                async move { answerer.submit(&body).await }
            },
            record_removal(database.clone(), removed),
        );
        Ok(Self {
            raft,
            alignment,
            database: database.clone(),
            contents,
            exchange,
            serving,
            applied: published.applied(),
            released,
        })
    }

    /// Have the control plane decide `command`: here when this node leads it, and otherwise by
    /// the member that leads, to which the command is handed over the link.
    ///
    /// When this returns `Ok`, the database holds the command's decision, the rows it added and
    /// this node's Session rows as they follow them. A command this node has seen decided is
    /// decided: nothing is written or sent for it again, which is how a caller that derives a
    /// command's identity from its cause settles it after a crash.
    ///
    /// A failure says what is known to have happened. After [`ControlError::Unavailable`] and
    /// [`ControlError::LeaderTookNothing`], nothing happened. After
    /// [`ControlError::DecisionUnknown`], the command was taken, or may have been, and no decision
    /// reached this node: it may have taken effect, or may yet. A registration naming content this
    /// node does not hold fails with [`StoreError::Artifact`] or [`StoreError::Blob`] for the first
    /// of it, and nothing is written or sent.
    pub(super) async fn submit(&self, command: Command) -> Result<(), SubmitError> {
        let admission = submit::admit(&self.database, &self.contents, &command).await?;
        match admission {
            Admission::Decided => return Ok(()),
            Admission::Lacking(lacking) => return Err(lacking.missing().into()),
            Admission::Open => {}
        }
        match self.seat()? {
            Seat::Stopped { reason } => {
                Err(ControlError::Unavailable(Unavailable::Stopped { reason }).into())
            }
            Seat::Leads => submit::write(&self.raft, &self.alignment, command).await,
            Seat::Follows { leader } => self.hand(&leader, command).await,
        }
    }

    /// Where a command of this node is decided now.
    ///
    /// Fails only for the faults: this node neither leads nor knows a leader, or the leader is
    /// not among the published members.
    fn seat(&self) -> Result<Seat, StoreError> {
        if let Some(reason) = self.stopped() {
            return Ok(Seat::Stopped { reason });
        }
        let forward = match self.raft.as_leader() {
            Ok(_) => return Ok(Seat::Leads),
            Err(forward) => forward,
        };
        let node = forward
            .leader_id
            .ok_or_else(|| StoreError::backend("this node does not lead, and no leader is known"))?
            .node;
        let name = self.exchange.member_name(node).ok_or_else(|| {
            StoreError::backend(format!("the leader {node} is not a member of the Space"))
        })?;
        Ok(Seat::Follows {
            leader: NodeRef { id: node, name },
        })
    }

    /// Why the replica stopped, when it has; it takes no command from then on.
    ///
    /// None as well for a replica that is stopping and has not said why yet;
    /// [`Consensus::ended`] waits for that.
    pub(super) fn stopped(&self) -> Option<String> {
        stopped(&self.raft)
    }

    /// Wait until the replica has ended by itself; why it stopped.
    pub(super) async fn ended(&self) -> String {
        ended(&self.raft).await
    }

    /// Stop the exchange and the replica, and wait until both have ended and let go of the
    /// database.
    ///
    /// openraft joins only the replica's main task; the task that applies entries ends after it.
    /// Fails when the replica or an answer of the exchange had panicked, after the same wait.
    pub(super) async fn stop(&self) -> Result<(), StoreError> {
        let serving_stopped = self.serving.stop().await;
        let joined = self.raft.try_shutdown().await;
        self.released.cancelled().await;
        // An operation whose caller stopped waiting, as an answer given up does, still runs to its
        // end: the next in the queue starts after it.
        self.database.run(|_| ()).await.backend()?;
        joined.backend()?;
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
    let space = AppliedSpace::read(connection).map_err(FoundedError::into_store)?;
    let Some(records) = space.records else {
        return Err(StoreError::backend(
            "the store is open and its Space is not founded",
        ));
    };
    let secrets = control::secrets::read(connection)?;
    let (mut members, mut removed) = (Vec::new(), Vec::new());
    for MemberRecord { member, state } in records {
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

impl super::SqliteStore {
    /// Why the control plane takes no command from this node now; none while it takes them.
    ///
    /// It reads where this node's commands are decided now and how the link stands with the
    /// member that leads, by the same rule a command of this node meets. Fails only for a fault
    /// of this store: a node that neither leads nor knows which member does.
    pub fn unavailable(&self) -> Result<Option<Unavailable>, StoreError> {
        self.unavailable_with(&self.links())
    }

    /// Why the control plane takes no command from this node, read against `links`, a sample of
    /// how the link stands that the caller shows beside it.
    pub(crate) fn unavailable_with(
        &self,
        links: &BTreeMap<NodeId, LinkState>,
    ) -> Result<Option<Unavailable>, StoreError> {
        Ok(unavailable(&self.consensus.seat()?, links))
    }

    /// The member that leads the control plane, by its name; none when this node does, or its
    /// replica stopped.
    pub(super) fn leader(&self) -> Result<Option<NodeName>, StoreError> {
        Ok(match self.consensus.seat()? {
            Seat::Follows { leader } => Some(leader.name),
            Seat::Leads | Seat::Stopped { .. } => None,
        })
    }

    /// Why this node's replica of the control plane stopped, when it has.
    ///
    /// A stopped replica applies nothing more until the host restarts, so the node learns of no
    /// later registration or memory. It is the replica's own fact, read without asking which member
    /// leads.
    pub(crate) fn control_plane_stopped(&self) -> Option<String> {
        self.consensus.stopped()
    }

    /// Have the control plane decide `body` under a new identity; how it was decided, as
    /// `decision` reads a command of its kind.
    pub(super) async fn decide<T: Send + 'static>(
        &self,
        body: CommandBody,
        decision: impl FnOnce(&Connection, CommandId) -> Result<T, StoreError> + Send + 'static,
    ) -> Result<T, SubmitError> {
        self.decide_as(CommandId::new(), body, decision).await
    }

    /// As [`Self::decide`], under the identity `id`, which the sender derived from the
    /// request's cause: sent again, the command reads its first decision.
    pub(super) async fn decide_as<T: Send + 'static>(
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
    pub(super) async fn decided<T: Send + 'static>(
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

/// Why `raft`'s replica stopped, when it has; it takes no command from then on.
fn stopped(raft: &Raft<TypeConfig, Machine>) -> Option<String> {
    raft.metrics()
        .borrow_watched()
        .running_state
        .as_ref()
        .err()
        .map(ToString::to_string)
}

/// Wait until `raft`'s replica has ended; why it stopped.
///
/// The replica is left to stop by itself, so the reason is its own: told to shut down first, it
/// would give that as the reason. Once its main task is joined it takes no command.
async fn ended(raft: &Raft<TypeConfig, Machine>) -> String {
    let is_stopped = |metrics: &RaftMetrics<TypeConfig>| metrics.running_state.is_err();
    // It ends without giving a reason only by panicking, which the join then reports.
    let _ = raft
        .wait(None)
        .metrics(is_stopped, "the replica stops")
        .await;
    let joined = raft.try_shutdown().await;
    stopped(raft)
        .or_else(|| joined.err().map(|panicked| panicked.to_string()))
        .unwrap_or_else(|| "no reason was given".into())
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
