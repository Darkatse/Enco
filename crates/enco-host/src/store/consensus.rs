//! This node's voter in the Space's Raft group, which puts the commands to the control plane in
//! one order.
//!
//! Its log and state live in the store's database, and applying what it commits is the
//! transaction that writes the control plane's tables. The founder alone votes, and so leads;
//! every other member learns the log from it over the link.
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
    database::CreatedTo,
    exchange::{Exchange, Serving},
};
use crate::{link::LinkState, sqlite::Ordered};
use enco_core::{Member, NodeId, NodeRef};
use enco_kernel::{ControlError, ControlPlane, StoreError, SubmitError, Unavailable};
use enco_space::{Command, SPACE_VERSION};
use log::Log;
use machine::Machine;
use network::Answerer;
use openraft::{
    Config, EmptyNode, Raft, RaftMetrics, ServerState, SnapshotPolicy,
    type_config::{
        alias::{EntryOf, LogIdOf, StoredMembershipOf, VoteOf},
        async_runtime::WatchReceiver,
    },
};
pub(super) use published::{AppliedSpace, Published};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fmt, io, sync::Arc};
use submit::Admission;
use submit::{Seat, unavailable};
use tokio::{
    sync::{Mutex, watch},
    task::JoinSet,
};
use tokio_util::sync::{CancellationToken, DropGuard};
pub(super) use wire::COMMAND_MAX_BYTES;

/// How long a request to another member may take before the voter gives it up, in milliseconds.
///
/// It is long enough for a request as large as a message may be to cross a slow connection:
/// nothing waits for a member that only learns the log, and a lost connection fails its
/// requests by itself. openraft takes the deadline of a request that carries entries from its
/// heartbeat interval. The heartbeats themselves are off: only a voter needs to hear from its
/// leader, and one member votes.
const REQUEST_DEADLINE_MS: u64 = 60_000;

/// A voter of the Space's Raft group: a node, and which of its joins this is.
///
/// A node that leaves and joins again is another voter, so one that lost its log never answers
/// for the one that had it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub(super) struct Voter {
    node: NodeId,
    joined: u32,
}

impl Voter {
    /// The voter of `node`. No member has left and joined again, so each is in its first join.
    fn of(node: NodeId) -> Self {
        Self { node, joined: 1 }
    }
}

impl fmt::Display for Voter {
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
    pub(super) TypeConfig: D = Proposal, R = (), NodeId = Voter, Node = EmptyNode
);

type Entry = EntryOf<TypeConfig>;
type LogId = LogIdOf<TypeConfig>;
type Vote = VoteOf<TypeConfig>;
type StoredMembership = StoredMembershipOf<TypeConfig>;

/// This node's voter, running, with the task that keeps the Raft group in step with the Space's
/// members.
pub(super) struct Consensus {
    raft: Raft<TypeConfig, Machine>,
    database: Ordered<Database>,
    /// This node's content: a registration goes on only while it holds what the registration
    /// names, and what the leader lacks is brought from here.
    contents: Arc<Contents>,
    /// What reaches the other members: the voter's requests go out through it, and it hands
    /// the voter what the others send it.
    exchange: Arc<Exchange>,
    /// The running inbound answering tasks started on `exchange`, owned by this voter.
    serving: Serving,
    /// How far the voter has applied, as it publishes it.
    ///
    /// Receives only: the sender belongs to the machine alone, so whoever waits on what the
    /// voter publishes learns of its end when the voter lets go of it.
    applied: watch::Receiver<Option<u64>>,
    /// Cancelled once no task of the voter holds its storage any more.
    released: CancellationToken,
    stop: CancellationToken,
    tasks: Mutex<JoinSet<()>>,
}

impl Consensus {
    /// Start `node`'s voter over `database`, created to do `created_to`; it reaches the other
    /// members through `exchange` and tells `published` what it applies.
    ///
    /// From then on, until it stops, `exchange` hands it the log the leader sends and the
    /// commands the other members hand this node.
    ///
    /// Either voter has published what its storage holds when this returns, so where a command
    /// is decided is read from the stored vote from then on. The voter of a database created to
    /// found a Space forms the Raft group by itself when the group does not exist, and this
    /// returns once it leads and the database reflects everything committed before, so what the
    /// caller reads next is current. The voter of a database created to join one waits for no
    /// other member: it takes the log from the leader as that reaches it, and the database may
    /// lag behind what the Space has decided.
    ///
    /// `published` was read from `database`: reading it refused a Space founded at another
    /// version than this host speaks, so no voter writes over one.
    pub(super) async fn start(
        database: &Ordered<Database>,
        node: NodeId,
        created_to: CreatedTo,
        exchange: Arc<Exchange>,
        published: Published,
        contents: Arc<Contents>,
    ) -> Result<Self, StoreError> {
        let voter = Voter::of(node);
        // Nothing but a test takes a snapshot, and the log is never purged. The election
        // timeouts only have to exceed the deadline: a voter alone in its group elects itself
        // without waiting for them.
        let config = Config {
            enable_heartbeat: false,
            heartbeat_interval: REQUEST_DEADLINE_MS,
            election_timeout_min: 2 * REQUEST_DEADLINE_MS,
            election_timeout_max: 3 * REQUEST_DEADLINE_MS,
            snapshot_policy: SnapshotPolicy::Never,
            ..Config::default()
        };
        let members = exchange.members();
        let record = database
            .run(|database| control::load(&mut database.connection))
            .await
            .backend()??;
        let (storage, released) = Storage::over(database.clone());
        let raft = Raft::new(
            voter.clone(),
            Arc::new(config.validate().backend()?),
            network::Members::over(Arc::clone(&exchange)),
            Log::new(storage.clone()),
            Machine::new(storage, node, published.clone(), record),
        )
        .await
        .backend()?;
        // The voter answers only once it has published what its storage holds, and `seat` reads
        // what it publishes: asked before that, it would find no vote and so no leader.
        let initialized = raft.is_initialized().await.backend()?;
        if created_to == CreatedTo::Found {
            if !initialized {
                raft.initialize(BTreeMap::from([(voter, EmptyNode {})]))
                    .await
                    .backend()?;
            }
            raft.wait_for_recovery(None).await.backend()?;
        }
        let stop = CancellationToken::new();
        let mut tasks = JoinSet::new();
        let answerer = Arc::new(Answerer::new(
            raft.clone(),
            database.clone(),
            contents.clone(),
        ));
        let appending = Arc::clone(&answerer);
        let serving = exchange.serve(
            move |body| {
                let answerer = Arc::clone(&appending);
                async move { answerer.append(&body).await }
            },
            move |body| {
                let answerer = Arc::clone(&answerer);
                async move { answerer.submit(&body).await }
            },
        );
        tasks.spawn(enlist(raft.clone(), members, stop.clone()));
        Ok(Self {
            raft,
            database: database.clone(),
            contents,
            exchange,
            serving,
            applied: published.applied(),
            released,
            stop,
            tasks: Mutex::new(tasks),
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
    /// [`ControlError::LeaderTookNothing`], nothing happened. After [`ControlError::Undecided`],
    /// the command was taken, or may have been, and no decision reached this node: it may yet
    /// take effect. A registration naming content this node does not hold fails with
    /// [`StoreError::Artifact`] or [`StoreError::Blob`] for the first of it, and nothing is
    /// written or sent.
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
            Seat::Leads => submit::write(&self.raft, command).await,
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

    /// Why the voter stopped, when it has; it takes no command from then on.
    ///
    /// None as well for a voter that is stopping and has not said why yet;
    /// [`Consensus::ended`] waits for that.
    pub(super) fn stopped(&self) -> Option<String> {
        stopped(&self.raft)
    }

    /// Wait until the voter, which is stopping, has ended; why it stopped.
    ///
    /// For a caller that saw the voter let go of something it holds for as long as it runs: a
    /// voter that goes on running keeps this waiting.
    pub(super) async fn ended(&self) -> String {
        ended(&self.raft).await
    }

    /// Stop the exchange, the voter, and its tasks, and wait until every one of them has ended
    /// and let go of the database.
    ///
    /// openraft joins only the voter's main task; the task that applies entries ends after it.
    /// Fails when a task had panicked, after the same wait.
    pub(super) async fn stop(&self) -> Result<(), StoreError> {
        self.stop.cancel();
        let serving_stopped = self.serving.stop().await;
        let mut tasks = self.tasks.lock().await;
        let mut panicked = None;
        while let Some(ended) = tasks.join_next().await {
            panicked = panicked.or(ended.err());
        }
        let joined = self.raft.try_shutdown().await;
        self.released.cancelled().await;
        joined.backend()?;
        serving_stopped?;
        panicked.map_or(Ok(()), |panicked| Err(StoreError::backend(panicked)))
    }
}

/// Keep the Raft group in step with the Space's `members` while this voter leads, until `stop`:
/// a member the group lacks becomes a learner of it.
///
/// It compares the two when it starts and after each change of the members, so a member whose
/// joining was applied just before a crash is enlisted at the next start. A member that could
/// not be enlisted is reported, and stays out of the group until the comparison runs again.
async fn enlist(
    raft: Raft<TypeConfig, Machine>,
    mut members: watch::Receiver<Arc<[Member]>>,
    stop: CancellationToken,
) {
    let enlisting = async {
        loop {
            let now = members.borrow_and_update().clone();
            for member in missing(&raft, &now) {
                let learner = Voter::of(member);
                if let Err(error) = raft.add_learner(learner, EmptyNode {}, false).await {
                    tracing::error!(%member, %error, "a member was not made a learner of the Raft group");
                }
            }
            if members.changed().await.is_err() {
                return;
            }
        }
    };
    stop.run_until_cancelled(enlisting).await;
}

/// The `members` the Raft group lacks; none while this voter does not lead, since only the
/// leader changes the group.
fn missing(raft: &Raft<TypeConfig, Machine>, members: &[Member]) -> Vec<NodeId> {
    let metrics = raft.metrics();
    let voter = metrics.borrow_watched();
    if voter.state != ServerState::Leader {
        return Vec::new();
    }
    let group = voter.membership_config.membership();
    members
        .iter()
        .map(|member| member.node)
        .filter(|node| group.get_node(&Voter::of(*node)).is_none())
        .collect()
}

/// The control plane as the database holds it.
///
/// An open store's Space is founded, so a database that has applied no founding is a fault.
pub(super) fn status(connection: &Connection) -> Result<ControlPlane, StoreError> {
    let space = AppliedSpace::read(connection).map_err(FoundedError::into_store)?;
    let (Some(members), Some(applied)) = (space.members, space.applied) else {
        return Err(StoreError::backend(
            "the store is open and its Space is not founded",
        ));
    };
    Ok(ControlPlane {
        space: SPACE_VERSION.0,
        applied,
        registration: control::registrations::latest(connection)?,
        members,
    })
}

impl super::SqliteStore {
    /// Why the control plane takes no command from this node now; none while it takes them.
    ///
    /// It reads where this node's commands are decided now and how the link stands with the
    /// member that leads, by the same rule a command of this node meets. Fails only for a fault
    /// of this store: a node that neither leads nor knows which member does.
    pub fn unavailable(&self) -> Result<Option<Unavailable>, StoreError> {
        self.unavailable_with(&self.exchange.states())
    }

    /// Why the control plane takes no command from this node, read against `links`, a sample of
    /// how the link stands that the caller shows beside it.
    pub(crate) fn unavailable_with(
        &self,
        links: &BTreeMap<NodeId, LinkState>,
    ) -> Result<Option<Unavailable>, StoreError> {
        Ok(unavailable(&self.consensus.seat()?, links))
    }

    /// Why this node's voter in the control plane stopped, when it has.
    ///
    /// A stopped voter applies nothing more until the host restarts, so the node learns of no
    /// later registration. It is the voter's own fact, read without asking which member leads.
    pub(crate) fn voter_stopped(&self) -> Option<String> {
        self.consensus.stopped()
    }
}

/// Why `raft`'s voter stopped, when it has; it takes no command from then on.
fn stopped(raft: &Raft<TypeConfig, Machine>) -> Option<String> {
    let metrics = raft.metrics();
    let voter = metrics.borrow_watched();
    voter.running_state.as_ref().err().map(ToString::to_string)
}

/// Wait until `raft`'s voter, which is stopping, has ended; why it stopped.
///
/// It is for a caller that saw the voter let go of something it holds for as long as it runs,
/// such as a command it took: a voter that goes on running keeps this waiting. The voter is
/// left to stop by itself, so the reason is its own: told to shut down first, it would give
/// that as the reason. Once its main task is joined it takes no command.
async fn ended(raft: &Raft<TypeConfig, Machine>) -> String {
    let is_stopped = |voter: &RaftMetrics<TypeConfig>| voter.running_state.is_err();
    // It ends without giving a reason only by panicking, which the join then reports.
    let _ = raft.wait(None).metrics(is_stopped, "the voter stops").await;
    let joined = raft.try_shutdown().await;
    stopped(raft)
        .or_else(|| joined.err().map(|panicked| panicked.to_string()))
        .unwrap_or_else(|| "the voter gave no answer".into())
}

/// What each task of the voter holds of the store: its database, and a share of the guard whose
/// end tells [`Consensus::stop`] that all of them are gone.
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

    /// Run one storage call of the voter in the database's order.
    async fn run<T: Send + 'static>(
        &self,
        call: impl FnOnce(&mut Connection) -> Result<T, StoreError> + Send + 'static,
    ) -> io::Result<T> {
        self.database
            .run(move |database| call(&mut database.connection))
            .await
            .map_err(io::Error::other)?
            .map_err(io::Error::other)
    }
}
