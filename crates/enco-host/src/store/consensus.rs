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
mod tables;
#[cfg(test)]
mod tests;
mod wire;

use super::{Database, backend, control, database::CreatedTo};
use crate::{link::Link, sqlite::Ordered};
use enco_core::{Member, NodeId};
use enco_kernel::{ControlPlane, StoreError};
use enco_space::{Command, SPACE_VERSION};
use log::Log;
use machine::Machine;
use openraft::{
    Config, EmptyNode, Raft, RaftMetrics, ServerState, SnapshotPolicy,
    errors::ClientWriteError,
    impls::ProgressResponder,
    type_config::{
        alias::{EntryOf, LogIdOf, StoredMembershipOf, VoteOf},
        async_runtime::WatchReceiver,
    },
};
pub(super) use published::Published;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fmt, io, sync::Arc};
use tokio::{
    sync::{Mutex, watch},
    task::JoinSet,
};
use tokio_util::sync::{CancellationToken, DropGuard};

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

/// This node's voter, running, with the tasks that answer the other members' voters and
/// keep the Raft group in step with the Space's members.
pub(super) struct Consensus {
    raft: Raft<TypeConfig, Machine>,
    /// Cancelled once no task of the voter holds its storage any more.
    released: CancellationToken,
    stop: CancellationToken,
    tasks: Mutex<JoinSet<()>>,
}

impl Consensus {
    /// Start `node`'s voter over `database`, which was created to do `created_to`; it reaches
    /// the other members over `link`, and tells `published` what it applies.
    ///
    /// The voter of a database created to found a Space forms the Raft group by itself when the
    /// group does not exist, and this returns once it leads and the database reflects everything
    /// committed before, so what the caller reads next is current. The voter of a database
    /// created to join one waits for nothing: it takes the log from the leader as that reaches
    /// it, and the database may lag behind what the Space has decided.
    ///
    /// `published` was read from `database`: reading it refused a Space founded at another
    /// version than this host speaks, so no voter writes over one.
    pub(super) async fn start(
        database: &Ordered<Database>,
        node: NodeId,
        created_to: CreatedTo,
        link: Arc<dyn Link>,
        published: Published,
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
        let members = published.members();
        let (storage, released) = Storage::over(database.clone());
        let raft = Raft::new(
            voter.clone(),
            Arc::new(config.validate().map_err(backend)?),
            network::Members::over(link.clone()),
            Log::new(storage.clone()),
            Machine::new(storage, node, published),
        )
        .await
        .map_err(backend)?;
        if created_to == CreatedTo::Found {
            if !raft.is_initialized().await.map_err(backend)? {
                raft.initialize(BTreeMap::from([(voter, EmptyNode {})]))
                    .await
                    .map_err(backend)?;
            }
            raft.wait_for_recovery(None).await.map_err(backend)?;
        }
        let stop = CancellationToken::new();
        let mut tasks = JoinSet::new();
        tasks.spawn(network::answer(raft.clone(), link, stop.clone()));
        tasks.spawn(enlist(raft.clone(), members, stop.clone()));
        Ok(Self {
            raft,
            released,
            stop,
            tasks: Mutex::new(tasks),
        })
    }

    /// Have the control plane decide `command`.
    ///
    /// When this returns, the database holds the command's decision, the rows it added and this
    /// node's Session rows as they follow them.
    ///
    /// A command too large to send to another member in one message is refused. A voter that had
    /// stopped takes nothing, and neither does one that only learns the log. One that stops with
    /// the command in hand says only that no decision appeared: it may have written the command
    /// to its log, and then applies it when it next runs. That voter has ended by the time this
    /// returns, so whatever comes next finds it stopped and reads why.
    pub(super) async fn submit(&self, command: Command) -> Result<(), StoreError> {
        let id = command.id;
        let undecided = |reason: String| StoreError::Undecided {
            command: id,
            reason,
        };
        // What enters the log must reach every member, one entry to a message at the least.
        let bytes = wire::payload_bytes(&command)?;
        if bytes > wire::COMMAND_MAX_BYTES {
            return Err(backend(format!(
                "command {id} takes {bytes} bytes, and the control plane takes at most {}",
                wire::COMMAND_MAX_BYTES
            )));
        }
        let (responder, decided) = ProgressResponder::complete_only();
        self.raft
            .client_write_ff(Proposal(command), Some(responder))
            .await
            .map_err(|stopped| StoreError::ControlPlaneStopped {
                reason: stopped.to_string(),
            })?;
        match decided.await {
            Ok(Ok(_)) => Ok(()),
            // Its entry was written, then dropped for another leader's, which may still hold it.
            Ok(Err(discarded @ ClientWriteError::LogEntryDiscarded(_))) => {
                Err(undecided(discarded.to_string()))
            }
            // A voter that only learns the log takes no command.
            Ok(Err(ClientWriteError::ForwardToLeader(_))) => Err(backend(
                "this node does not vote in the Space's control plane, and only the voter takes \
                 commands",
            )),
            // Refused before an entry was written.
            Ok(Err(refused)) => Err(backend(refused)),
            // The voter let go of the command without an answer, which it does only as it
            // stops.
            Err(_) => Err(undecided(self.ended().await)),
        }
    }

    /// Wait until the voter, which is stopping, has ended; why it stopped.
    ///
    /// It is for a caller that saw the voter let go of something it holds for as long as it
    /// runs, such as a command it took or the channel it publishes on: a voter that goes on
    /// running keeps this waiting. The voter is left to stop by itself, so the reason is its
    /// own: told to shut down first, it would give that as the reason. Once its main task is
    /// joined it takes no command.
    pub(super) async fn ended(&self) -> String {
        let stopped = |voter: &RaftMetrics<TypeConfig>| voter.running_state.is_err();
        // It ends without giving a reason only by panicking, which the join then reports.
        let _ = self
            .raft
            .wait(None)
            .metrics(stopped, "the voter stops")
            .await;
        let joined = self.raft.try_shutdown().await;
        self.stopped()
            .or_else(|| joined.err().map(|panicked| panicked.to_string()))
            .unwrap_or_else(|| "the voter gave no answer".into())
    }

    /// Why the voter stopped, when it has; it takes no command from then on.
    ///
    /// None as well for a voter that is stopping and has not said why yet;
    /// [`Consensus::ended`] waits for that.
    pub(super) fn stopped(&self) -> Option<String> {
        let metrics = self.raft.metrics();
        let voter = metrics.borrow_watched();
        voter.running_state.as_ref().err().map(ToString::to_string)
    }

    /// Stop the voter and its tasks, and wait until every one of them has ended and let go of
    /// the database.
    ///
    /// openraft joins only the voter's main task; the task that applies entries ends after it.
    /// Fails when a task had panicked, after the same wait.
    pub(super) async fn stop(&self) -> Result<(), StoreError> {
        self.stop.cancel();
        let mut tasks = self.tasks.lock().await;
        let mut panicked = None;
        while let Some(ended) = tasks.join_next().await {
            panicked = panicked.or(ended.err());
        }
        let joined = self.raft.try_shutdown().await;
        self.released.cancelled().await;
        joined.map_err(backend)?;
        panicked.map_or(Ok(()), |panicked| Err(backend(panicked)))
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

/// The control plane as the database holds it; `stopped` is why its voter stopped, if it has.
///
/// An open store's Space is founded, so a database that has applied no founding is a fault.
pub(super) fn status(
    connection: &Connection,
    stopped: Option<String>,
) -> Result<ControlPlane, StoreError> {
    let founded = control::founded(connection)?;
    let applied = tables::applied(connection)?
        .filter(|_| founded)
        .ok_or_else(|| backend("the store is open and its Space is not founded"))?;
    Ok(ControlPlane {
        space: SPACE_VERSION.0,
        applied: applied.index(),
        registration: control::registrations::latest(connection)?,
        members: control::members(connection)?,
        stopped,
    })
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
