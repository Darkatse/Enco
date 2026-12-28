mod contact_notices;
mod following;
mod input;
mod lifecycle;
mod overview;
mod serving;
mod succession;
mod takeover;
pub use input::RoamRequested;
pub use lifecycle::{ConversationRoot, Halted, RootOnly};
pub use overview::{
    ContextUsage, LastRequest, NoReplyModel, ReplyModel, RunOverview, RunState, SessionOverview,
};
pub use succession::HolderAbsence;
pub use takeover::Takeover;

use crate::{
    phrase::name_list,
    reach::read_back,
    session::{HeldTrees, SessionDeps, lock},
    snapshot::{Handler, Snapshot},
    *,
};
use enco_core::*;
use std::sync::{Arc, Mutex};
use tokio_util::sync::CancellationToken;

/// Ports assembled once by the application; no service locator is involved.
pub struct KernelDeps {
    /// Durable authority.
    pub store: Arc<dyn Store>,
    /// Sole owner of plugin generations and published exports.
    pub registry: Arc<Registry>,
    /// This node's Enco home.
    pub home: Home,
    /// The machine this node runs on.
    pub machine: Machine,
    /// The memories offered once per Round.
    pub memories: Arc<dyn ContextSource>,
    /// Host capabilities exposed through the ordinary Tool port.
    pub tools: Vec<Arc<dyn Tool>>,
    /// The Space's other nodes, as calls from here reach them.
    pub remote_nodes: Arc<dyn RemoteNodes>,
    /// Clock supplied by the host or tests.
    pub clock: Arc<dyn Clock>,
}

/// Single-node execution owner. Sessions serialize their own Log writes.
pub struct Kernel {
    scheduler: Mutex<Option<tokio::task::JoinHandle<()>>>,
    /// The tasks that act on what changes in the store.
    following: Mutex<Vec<tokio::task::JoinHandle<()>>>,
    pub(crate) deps: Arc<SessionDeps>,
}

/// What the kernel executes on this node now.
#[derive(serde::Serialize)]
pub struct Status {
    /// Owner's timezone from the selected configuration.
    pub timezone: Tz,
    /// Policy observed at the next Round boundary.
    pub safe_mode: bool,
    /// Available profile names; endpoint credentials are never exposed.
    pub profiles: Vec<ProfileName>,
    /// Every Session this node knows, as [`Kernel::sessions`] lists them.
    pub sessions: Vec<SessionStatus>,
    /// Failure that stopped the Scheduler, if any.
    pub scheduler_stopped: Option<String>,
}

/// A Session this node knows, with where it runs and what this node sees of it there, which
/// serialize beside the record's own fields.
#[derive(serde::Serialize)]
pub struct SessionStatus {
    /// Durable Session metadata.
    #[serde(flatten)]
    pub session: SessionRecord,
    /// Where it runs, with what its actor is doing when that is here.
    #[serde(flatten)]
    pub place: Place<ActorState>,
    /// How the node that holds it is absent; none while it is there, or is this node.
    pub holder_absence: Option<HolderAbsence>,
}

/// What a Session's actor on this node is doing now: one of these, the first that holds.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ActorState {
    /// Nothing: a failure stopped it, and it takes nothing until the host restarts.
    Stopped {
        /// The failure.
        reason: String,
    },
    /// It executes a Run.
    Running,
    /// Its root is leaving for another node, and it goes there too.
    Leaving {
        /// The node, by its name in the Space.
        to: NodeName,
    },
    /// It waits for a slot to start a child's Run.
    Waiting {
        /// Its place among those that wait, starting at one.
        position: usize,
    },
    /// It waits for something to do.
    Idle,
}

/// Public command failure; Round failures are recorded in the Log instead.
#[derive(Debug, thiserror::Error)]
pub enum KernelError {
    /// A durable operation failed.
    #[error(transparent)]
    Store(StoreError),
    /// This node has no decision of the control plane on a command.
    #[error(transparent)]
    Control(#[from] ControlError),
    /// Schedules could not be read back into occurrences.
    #[error(transparent)]
    Schedule(#[from] ScheduleError),
    /// Invalid composition-root input.
    #[error("configuration: {0}")]
    Config(String),
    /// New owners cannot be registered after shutdown starts.
    #[error("kernel is shutting down")]
    ShuttingDown,
    /// An owner task exited without completing its normal shutdown path.
    #[error("owner task failed: {0}")]
    TaskFailed(String),
    /// The actor stopped after an owner could not commit its state.
    #[error("session {0} is stopped: {1}")]
    SessionStopped(SessionId, String),
    /// The requested Session has no matching recorded Attempt.
    #[error("session {0} has no attempt {1}")]
    UnknownAttempt(SessionId, String),
    /// A persisted plan cannot be decoded or resolved against its recorded history.
    #[error("attempt {attempt}: invalid recorded plan: {reason}")]
    InvalidPlan {
        /// Attempt which references the invalid plan.
        attempt: AttemptId,
        /// Decoding or resolution failure.
        reason: String,
    },
    /// No such Session is registered.
    #[error("unknown session {0}")]
    UnknownSession(SessionId),
    /// This node had the Session and has it no more.
    #[error(
        "session {0} is no more: it was created on this node after another node had taken its tree over"
    )]
    SessionGone(SessionId),
    /// A name or ID did not resolve to a Session to act on.
    #[error(transparent)]
    Lookup(#[from] SessionLookupError),
    /// The requested profile is absent from the node configuration.
    #[error("unknown profile {0}")]
    UnknownProfile(ProfileName),
    /// The requested working directory is not an absolute UTF-8 path.
    #[error(transparent)]
    InvalidWorkingDir(#[from] InvalidWorkingDir),
    /// A child goes where its root goes, so only a root is asked to go or taken over.
    #[error("`{child}` goes where `{root}` goes: {} `{root}` instead", .asked.verb())]
    NotARoot {
        /// The child the owner addressed.
        child: SessionName,
        /// The root it goes with.
        root: SessionName,
        /// What was asked.
        asked: RootOnly,
    },
    /// A tree is not taken over from a node that this one is connected with.
    #[error(
        "`{root}` is on `{holder}`, which is connected. Have it come here itself: run `enco roam {root} {here}`. If it cannot, stop Enco on `{holder}` first."
    )]
    HolderConnected {
        /// The root of the tree.
        root: SessionName,
        /// The node that holds it.
        holder: NodeName,
        /// This node.
        here: NodeName,
    },
    /// Another node came to hold a tree before this one took it over.
    #[error("`{root}` is on `{}` now: that came first", .holder.name)]
    TakenElsewhere {
        /// The root of the tree.
        root: SessionName,
        /// The node that holds it now.
        holder: Holder,
    },
    /// A root was to go to a node where no Session works.
    #[error(
        "{}; the nodes to choose from are {}",
        match .why {
            NotFullNode::Unknown => format!("the Space has no node named `{node}`"),
            NotFullNode::Witness => format!("`{node}` only votes, so no Session can go there"),
        },
        name_list(.full_nodes)
    )]
    NotFullNode {
        /// The name given.
        node: NodeName,
        /// Why no Session works there.
        why: NotFullNode,
        /// The nodes where Sessions work, by name.
        full_nodes: Vec<NodeName>,
    },
    /// There is nothing to go back to where a backtrack points.
    #[error(
        "session {session} cannot go back to {}:{}: there is no message or Round there",
        .to.epoch.0,
        .to.seq.0
    )]
    Backtrack {
        /// The Session the owner addressed.
        session: SessionId,
        /// The position the owner pointed at.
        to: LogPos,
    },
}

impl From<SessionArchived> for KernelError {
    fn from(archived: SessionArchived) -> Self {
        Self::Lookup(archived.into())
    }
}

impl From<StoreError> for KernelError {
    /// A Session the store does not know is the kernel's own `UnknownSession`.
    fn from(error: StoreError) -> Self {
        match error {
            StoreError::UnknownSession(session) => Self::UnknownSession(session),
            error => Self::Store(error),
        }
    }
}

impl From<SubmitError> for KernelError {
    fn from(error: SubmitError) -> Self {
        match error {
            SubmitError::Control(error) => Self::Control(error),
            SubmitError::Store(error) => error.into(),
        }
    }
}

/// A delivery failure with the Session name resolved before presentation.
#[derive(serde::Serialize)]
pub struct DeliveryStatus {
    /// Original delivery and settlement facts.
    #[serde(flatten)]
    pub settlement: DeliverySettlement,
    /// The Session that produced the delivery.
    pub session: SessionRef,
}

impl Kernel {
    /// Bind capabilities, and start the actor of every Session that needs one here: this node holds
    /// it, and its Log has not ended.
    pub async fn start(deps: KernelDeps) -> Result<Self, KernelError> {
        let snapshot = Arc::new(Snapshot::new(deps.store.node().name, &deps)?);
        // Listened to before the Sessions are read, so nothing written after that is missed.
        let applied = deps.store.applied();
        let inputs = deps.store.inbox_changes();
        let kernel = Self {
            scheduler: Mutex::new(None),
            following: Mutex::new(Vec::new()),
            deps: Arc::new(SessionDeps {
                home: deps.home,
                machine: deps.machine,
                store: deps.store,
                clock: deps.clock,
                registry: deps.registry,
                remote_nodes: deps.remote_nodes,
                snapshot,
                shutdown: CancellationToken::new(),
                trees: HeldTrees::default(),
                slots: Arc::default(),
                scheduler_stopped: Mutex::default(),
            }),
        };
        kernel.deps.update_actors().await?;
        *lock(&kernel.following) = vec![
            following::start(kernel.deps.clone(), inputs, applied),
            succession::start(kernel.deps.clone()),
            contact_notices::start(kernel.deps.clone()),
        ];
        *lock(&kernel.scheduler) = Some(crate::scheduler::start(kernel.deps.clone()));
        Ok(kernel)
    }

    /// Check protocol update acceptance before preparing its content or routes.
    pub async fn connection_update_seen(
        &self,
        key: &str,
        update: &str,
    ) -> Result<bool, KernelError> {
        Ok(self.deps.store.connection_update_seen(key, update).await?)
    }

    /// Read a connection's last accepted state.
    pub async fn connection(&self, key: &str) -> Result<Option<serde_json::Value>, KernelError> {
        Ok(self.deps.store.connection(key).await?)
    }

    /// Read recent final failures, retaining their original Session and Log references.
    ///
    /// Those of a Session this node has no more are left out: nothing can be done about them.
    pub async fn delivery_failures(&self, key: &str) -> Result<Vec<DeliveryStatus>, KernelError> {
        let failures = self.deps.store.delivery_failures(key).await?;
        let mut result = Vec::with_capacity(failures.len());
        for settlement in failures {
            let session = self.deps.store.session(settlement.delivery.session);
            if let Some(session) = session.await? {
                result.push(DeliveryStatus {
                    settlement,
                    session: session.reference(),
                });
            }
        }
        Ok(result)
    }

    /// Where the replies of `session` go after the entry at `through`, by its Log as it is now;
    /// none when no input before that asked for a reply.
    ///
    /// Whoever remembers a destination reads it anew where the Session was taken over: an input
    /// that chose it may have been left out.
    pub async fn reply_destination(
        &self,
        session: SessionId,
        through: LogPos,
    ) -> Result<Option<ReplyDestination>, KernelError> {
        let latest = |entries: &[Entry]| {
            let mut before = entries.iter().rev().filter(|entry| entry.pos <= through);
            before.find_map(|entry| {
                let event = entry.body.consumed()?;
                Some((entry.pos, event.reply_destination()?))
            })
        };
        let reach = |entries: &[Entry]| latest(entries).map(|(pos, _)| pos);
        let entries = read_back(self.deps.store.as_ref(), session, reach).await?;
        Ok(latest(&entries).map(|(_, destination)| destination))
    }

    /// Find where a channel message with this protocol ID became a Session's input.
    ///
    /// Commands recorded as inputs, such as backtracks, never match.
    pub async fn consumed_message(
        &self,
        protocol: &str,
        account: &str,
        conversation: &str,
        message: &str,
    ) -> Result<Option<ConsumedMessage>, KernelError> {
        Ok(self
            .deps
            .store
            .consumed_message(protocol, account, conversation, message)
            .await?)
    }

    /// Find the connection's delivery to `target` that sent the protocol message `message`.
    pub async fn delivered_message(
        &self,
        key: &str,
        target: &str,
        message: &str,
    ) -> Result<Option<Delivery>, KernelError> {
        Ok(self
            .deps
            .store
            .delivered_message(key, target, message)
            .await?)
    }

    /// Read what a Session commits from now on, until its Log ends.
    ///
    /// The Log of an archived Session that has taken its halt has ended, so there is nothing more
    /// to read of it. One that a failure stopped is read like any other.
    pub async fn subscribe(&self, session: SessionId) -> Result<LogReader, KernelError> {
        let session = self.session(session).await?;
        LogReader::from_now(self.deps.store.clone(), session.id).await
    }

    /// The Sessions whose Log gets entries from now on, for whoever reads the Logs of several.
    pub fn log_changes(&self) -> SessionChanges {
        self.deps.store.log_changes()
    }

    /// Signal the Run a Session is executing now, whose actor settles its work before it ends;
    /// returns whether there was one.
    ///
    /// Fails with `SessionStopped` when a failure stopped the Session, and with `HeldElsewhere`
    /// when another node holds it.
    pub async fn cancel(&self, session: SessionId) -> Result<bool, KernelError> {
        self.ensure_held(session, HolderOnly::CancelRun).await?;
        let Some(actor) = self.deps.trees.actor(session) else {
            return Ok(false);
        };
        actor.ensure_serving()?;
        Ok(actor.cancel_run())
    }

    /// Change the policy observed at the next Round boundary.
    pub async fn set_safe_mode(&self, enabled: bool) -> Result<(), KernelError> {
        Ok(self.deps.store.set_safe_mode(enabled).await?)
    }

    /// Where `session` runs, as the store knows it, with what its actor is doing when that is here.
    fn place(&self, session: &SessionRecord, elsewhere: Option<Elsewhere>) -> Place<ActorState> {
        elsewhere.map_or_else(|| Place::Here(self.deps.state(session)), Place::Elsewhere)
    }

    /// Every Session this node knows, archived ones included, in name order: those it holds, and
    /// its copies of those that other nodes hold.
    pub async fn sessions(&self) -> Result<Vec<SessionStatus>, KernelError> {
        let known = self.deps.store.sessions().await?;
        let absences = self.holder_absences(&known).await?;
        let mut sessions: Vec<_> = known
            .into_iter()
            .map(|KnownSession { session, elsewhere }| SessionStatus {
                place: self.place(&session, elsewhere),
                holder_absence: absences.get(&session.root).cloned(),
                session,
            })
            .collect();
        sessions.sort_by(|a, b| a.session.name.cmp(&b.session.name));
        Ok(sessions)
    }

    /// Read immutable facts in structural order.
    pub async fn log(
        &self,
        session: SessionId,
        after: Option<LogPos>,
    ) -> Result<Vec<Entry>, KernelError> {
        Ok(self.deps.store.log(session, after).await?)
    }

    /// The frozen plan an Attempt recorded at `hash`, including the tools it disclosed.
    pub async fn plan(&self, hash: &ContentHash) -> Result<ContextPlan, KernelError> {
        Ok(self.deps.store.plan(hash).await?)
    }

    /// Plugin commands share the registry used by completion and embedding callers.
    pub fn registry(&self) -> &Arc<Registry> {
        &self.deps.registry
    }

    /// Signal cancellation and wait for every owner to stop.
    pub async fn shutdown(&self) -> Result<(), KernelError> {
        self.deps.shutdown.cancel();
        // Await every owner even if an earlier join fails.
        let mut failure = None;
        let trees = self.deps.trees.all().into_iter();
        for actor in trees.flat_map(|tree| tree.actors()) {
            let task = lock(&actor.task).take();
            if let Some(task) = task
                && let Err(error) = task.await
            {
                failure = Some(KernelError::TaskFailed(format!(
                    "Session {}: {error}",
                    actor.id
                )));
            }
        }
        let scheduler = lock(&self.scheduler).take();
        if let Some(task) = scheduler
            && let Err(error) = task.await
        {
            failure = Some(KernelError::TaskFailed(format!("Scheduler: {error}")));
        }
        let following = std::mem::take(&mut *lock(&self.following));
        for task in following {
            if let Err(error) = task.await {
                failure = Some(KernelError::TaskFailed(format!(
                    "following the store: {error}"
                )));
            }
        }
        match failure {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
}

impl Drop for Kernel {
    fn drop(&mut self) {
        self.deps.shutdown.cancel();
    }
}
