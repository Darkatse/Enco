//! This node's voter in the Space's Raft group, which puts the commands to the control plane in
//! one order.
//!
//! Its log and state live in the store's database, and applying what it commits is the
//! transaction that writes the control plane's tables. The group has one member, so nothing
//! here reaches another node.
mod log;
mod machine;
mod tables;
#[cfg(test)]
mod tests;

use super::{Database, backend, control};
use crate::sqlite::Ordered;
use enco_core::NodeId;
use enco_kernel::{ControlPlane, StoreError};
use enco_space::{Command, SPACE_VERSION};
use log::Log;
use machine::Machine;
use openraft::{
    Config, EmptyNode, Raft, RaftMetrics, RaftNetworkFactory, RaftNetworkV2, SnapshotPolicy,
    errors::{ClientWriteError, RPCError, ReplicationClosed, StreamingError, Unreachable},
    impls::ProgressResponder,
    network::RPCOption,
    raft::{AppendEntriesRequest, AppendResult, SnapshotResponse, VoteRequest, VoteResponse},
    type_config::{
        alias::{EntryOf, LogIdOf, SnapshotOf, StoredMembershipOf, VoteOf},
        async_runtime::WatchReceiver,
    },
};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fmt, io, sync::Arc};
use tokio_util::sync::{CancellationToken, DropGuard};

/// A member of the Space's Raft group: a node, and which of its joins this is.
///
/// A node that leaves and joins again is another member, so a member that lost its log never
/// answers for the one that had it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub(super) struct Member {
    node: NodeId,
    joined: u32,
}

impl fmt::Display for Member {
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
    pub(super) TypeConfig: D = Proposal, R = (), NodeId = Member, Node = EmptyNode
);

type Entry = EntryOf<TypeConfig>;
type LogId = LogIdOf<TypeConfig>;
type Vote = VoteOf<TypeConfig>;
type StoredMembership = StoredMembershipOf<TypeConfig>;

/// This node's voter, running.
pub(super) struct Consensus {
    raft: Raft<TypeConfig, Machine>,
    /// Cancelled once no task of the voter holds its storage any more.
    released: CancellationToken,
}

impl Consensus {
    /// Start `node`'s voter over `database` and make sure its Space is founded.
    ///
    /// Returns once the voter leads and the database reflects everything committed before, so
    /// what the caller reads next is current. A Space founded at another version than this host
    /// speaks is refused before the voter writes anything.
    pub(super) async fn start(
        database: &Ordered<Database>,
        node: NodeId,
    ) -> Result<Self, StoreError> {
        let founded = database
            .run(|database| control::founded(&database.connection))
            .await
            .map_err(backend)??;
        let member = Member { node, joined: 1 };
        // Alone in its group, the voter has no one to send heartbeats to; and nothing but a
        // test takes a snapshot yet.
        let config = Config {
            enable_heartbeat: false,
            snapshot_policy: SnapshotPolicy::Never,
            ..Config::default()
        };
        let (storage, released) = Storage::over(database.clone());
        let raft = Raft::new(
            member.clone(),
            Arc::new(config.validate().map_err(backend)?),
            NoPeers,
            Log::new(storage.clone()),
            Machine::new(storage, node),
        )
        .await
        .map_err(backend)?;
        if !raft.is_initialized().await.map_err(backend)? {
            raft.initialize(BTreeMap::from([(member, EmptyNode {})]))
                .await
                .map_err(backend)?;
        }
        raft.wait_for_recovery(None).await.map_err(backend)?;
        let consensus = Self { raft, released };
        if !founded {
            // A founding that a crash left committed has been applied by now; this one then
            // carries the same identity and changes nothing.
            consensus.submit(Command::found()).await?;
        }
        Ok(consensus)
    }

    /// Have the control plane decide `command`.
    ///
    /// When this returns, the database holds the command's decision, the rows it added and this
    /// node's Session rows as they follow them.
    ///
    /// A voter that had stopped takes nothing. One that stops with the command in hand says
    /// only that no decision appeared: it may have written the command to its log, and then
    /// applies it when it next runs. That voter has ended by the time this returns, so
    /// whatever comes next finds it stopped and reads why.
    pub(super) async fn submit(&self, command: Command) -> Result<(), StoreError> {
        let id = command.id;
        let undecided = |reason: String| StoreError::Undecided {
            command: id,
            reason,
        };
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
            // Refused before an entry was written.
            Ok(Err(refused)) => Err(backend(refused)),
            // The voter let go of the command without an answer, which it does only as it
            // stops.
            Err(_) => Err(undecided(self.ended().await)),
        }
    }

    /// Wait until the voter, which is stopping, has ended; why it stopped.
    ///
    /// It is left to stop by itself, so the reason is its own: told to shut down first, it
    /// would give that as the reason. Once its main task is joined it takes no command.
    async fn ended(&self) -> String {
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
    pub(super) fn stopped(&self) -> Option<String> {
        let metrics = self.raft.metrics();
        let voter = metrics.borrow_watched();
        voter.running_state.as_ref().err().map(ToString::to_string)
    }

    /// Stop the voter, and wait until every task of it has ended and let go of the database.
    ///
    /// openraft joins only the voter's main task; the task that applies entries ends after it.
    /// Fails when the main task had panicked, after the same wait.
    pub(super) async fn stop(&self) -> Result<(), StoreError> {
        let joined = self.raft.try_shutdown().await;
        self.released.cancelled().await;
        joined.map_err(backend)
    }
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

/// The transport of a group with one member: there is no other member to reach.
struct NoPeers;

fn no_peer() -> Unreachable<TypeConfig> {
    Unreachable::new(&io::Error::new(
        io::ErrorKind::NotConnected,
        "this Space has no other member",
    ))
}

impl RaftNetworkFactory<TypeConfig> for NoPeers {
    type Network = Self;

    async fn new_client(&mut self, _: Member, _: &EmptyNode) -> Self {
        Self
    }
}

impl RaftNetworkV2<TypeConfig> for NoPeers {
    type SnapshotData = control::Snapshot;

    async fn append_entries(
        &mut self,
        _: AppendEntriesRequest<TypeConfig>,
        _: RPCOption,
    ) -> Result<AppendResult<TypeConfig>, RPCError<TypeConfig>> {
        Err(RPCError::Unreachable(no_peer()))
    }

    async fn vote(
        &mut self,
        _: VoteRequest<TypeConfig>,
        _: RPCOption,
    ) -> Result<VoteResponse<TypeConfig>, RPCError<TypeConfig>> {
        Err(RPCError::Unreachable(no_peer()))
    }

    async fn full_snapshot(
        &mut self,
        _: Vote,
        _: SnapshotOf<TypeConfig, control::Snapshot>,
        _: impl Future<Output = ReplicationClosed> + openraft::OptionalSend + 'static,
        _: RPCOption,
    ) -> Result<SnapshotResponse<TypeConfig>, StreamingError<TypeConfig>> {
        Err(StreamingError::Unreachable(no_peer()))
    }
}
