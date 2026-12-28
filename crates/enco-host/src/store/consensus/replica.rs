//! This node's replica in the Space's Raft group: how it runs, which node leads as far as it knows,
//! and how it ends.
use super::{
    BackendResult, CreatedTo, Exchange, Machine, Published, ReplicaId, TypeConfig, log::Log,
    network::Members,
};
use crate::store::own_lease::OwnLease;
use enco_core::NodeId;
use enco_kernel::StoreError;
use openraft::{
    Config, EmptyNode, Raft, RaftMetrics, SnapshotPolicy, metrics::RaftServerMetrics,
    type_config::async_runtime::WatchReceiver,
};
use std::{collections::BTreeMap, sync::Arc};

/// How often the leader tells every other member how far the log is committed, in milliseconds.
///
/// A member applies only what it was told is committed, and does not keep that: one that stopped
/// before it applied the last entries learns it anew from this, not from the next command. The
/// voters go by it as well: they elect another leader ten to twelve seconds after they last heard
/// from one.
const HEARTBEAT_INTERVAL_MS: u64 = 2_000;

/// This node's replica, as each of the tasks around it holds it.
///
/// Whether it leads and which node does are read from one report of its role, so a task that waits
/// for the next report misses no change.
#[derive(Clone)]
pub(super) struct Replica {
    pub(super) node: NodeId,
    /// Whether the node is a witness, which votes and holds none of the content that commands name.
    pub(super) witness: bool,
    pub(super) raft: Raft<TypeConfig, Machine>,
    /// What it reaches the other members through.
    pub(super) exchange: Arc<Exchange>,
    /// What the store tells of the Space, as the replica applies it.
    pub(super) published: Published,
    /// When the control plane last confirmed this node.
    pub(super) lease: Arc<OwnLease>,
}

impl Replica {
    /// The replica of `node` over `log` and `machine`, which reaches the other ones through
    /// `exchange`.
    ///
    /// `published` tells what `machine` applies, and `lease` when the node was last confirmed.
    pub(super) async fn new(
        node: NodeId,
        witness: bool,
        exchange: Arc<Exchange>,
        published: Published,
        log: Log,
        machine: Machine,
        lease: Arc<OwnLease>,
    ) -> Result<Self, StoreError> {
        let config = Arc::new(config(witness).validate().backend()?);
        let members = Members::over(Arc::clone(&exchange));
        let raft = Raft::new(ReplicaId::of(node), config, members, log, machine).await;
        Ok(Self {
            node,
            witness,
            raft: raft.backend()?,
            exchange,
            published,
            lease,
        })
    }

    /// Have the replica begin, over a database that was created to do `created_to`.
    ///
    /// It answers only once it has published what its storage holds, so which node leads is read
    /// from the stored vote from then on.
    pub(super) async fn begin(&self, created_to: CreatedTo) -> Result<(), StoreError> {
        let this = ReplicaId::of(self.node);
        let initialized = self.raft.is_initialized().await.backend()?;
        if created_to == CreatedTo::Found && !initialized {
            let alone = BTreeMap::from([(this.clone(), EmptyNode {})]);
            self.raft.initialize(alone).await.backend()?;
        }
        let votes_alone = self.raft.with_raft_state(move |state| {
            let group = state.membership_state.effective();
            group.voter_ids().eq([this])
        });
        if votes_alone.await.backend()? {
            self.raft.wait_for_recovery(None).await.backend()?;
        }
        Ok(())
    }

    /// Whether this replica leads.
    pub(super) fn leads(&self) -> bool {
        self.raft
            .server_metrics()
            .borrow_watched()
            .state
            .is_leader()
    }

    /// Resolve once this replica does not lead.
    pub(super) async fn leads_no_more(&self) {
        let mut role = self.raft.server_metrics();
        // One that has stopped leads no more either.
        let _ = role.wait_until(|role| !role.state.is_leader()).await;
    }

    /// The node that leads, this one included, as far as this node knows; none as while one is
    /// being elected.
    pub(super) fn leader(&self) -> Option<NodeId> {
        leader_in(&self.raft.server_metrics().borrow_watched())
    }

    /// Resolve once this node knows of a leader other than `asked`.
    pub(super) async fn next_leader(&self, asked: Option<NodeId>) {
        let another = |role: &RaftServerMetrics<TypeConfig>| {
            let leader = leader_in(role);
            leader.is_some() && leader != asked
        };
        let mut role = self.raft.server_metrics();
        if role.wait_until(another).await.is_err() {
            // One that has stopped learns of no other leader.
            std::future::pending::<()>().await;
        }
    }

    /// Why this replica stopped, when it has; it takes no command from then on.
    ///
    /// None as well for one that is stopping and has not said why yet; [`Replica::ended`] waits for
    /// that.
    pub(super) fn stopped(&self) -> Option<String> {
        let metrics = self.raft.metrics();
        let running = &metrics.borrow_watched().running_state;
        running.as_ref().err().map(ToString::to_string)
    }

    /// Wait until this replica has ended by itself; why it stopped.
    ///
    /// It is left to stop by itself, so the reason is its own: told to shut down first, it would
    /// give that as the reason. Once its main task is joined it takes no command.
    pub(super) async fn ended(&self) -> String {
        let is_stopped = |metrics: &RaftMetrics<TypeConfig>| metrics.running_state.is_err();
        // It ends without giving a reason only by panicking, which the join then reports.
        let _ = self
            .raft
            .wait(None)
            .metrics(is_stopped, "the replica stops")
            .await;
        let joined = self.raft.try_shutdown().await;
        self.stopped()
            .or_else(|| joined.err().map(|panicked| panicked.to_string()))
            .unwrap_or_else(|| "no reason was given".into())
    }
}

/// The node that leads, as one report of a replica's role has it.
fn leader_in(role: &RaftServerMetrics<TypeConfig>) -> Option<NodeId> {
    let leader = role.current_leader.as_ref()?;
    // The vote of a replica that led before it restarted names it until another is elected.
    (*leader != role.id || role.state.is_leader()).then_some(leader.node)
}

/// How a replica runs; that of a `witness` votes and never campaigns, not even once it has started
/// again after a moment in which it led.
fn config(witness: bool) -> Config {
    // Nothing but a test takes a snapshot, and the log is never purged. A replica campaigns only
    // when enough others say they would vote for it, so one that comes back after it was cut off
    // disturbs no one.
    Config {
        heartbeat_interval: HEARTBEAT_INTERVAL_MS,
        election_timeout_min: 2 * HEARTBEAT_INTERVAL_MS,
        election_timeout_max: 3 * HEARTBEAT_INTERVAL_MS,
        enable_pre_vote: Some(true),
        enable_elect: !witness,
        enable_leader_restore: Some(!witness),
        snapshot_policy: SnapshotPolicy::Never,
        ..Config::default()
    }
}
