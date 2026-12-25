mod following;
mod input;
mod lifecycle;
mod overview;
pub use lifecycle::{ConversationRoot, Halted};
pub use overview::{
    ContextUsage, LastRequest, NoReplyModel, ReplyModel, RunState, SessionOverview,
};

use crate::{
    session::{Actors, SessionDeps, lock},
    snapshot::Snapshot,
    *,
};
use enco_core::*;
use std::sync::{Arc, Mutex};
use tokio::sync::broadcast;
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
    /// Clock supplied by the host or tests.
    pub clock: Arc<dyn Clock>,
}

/// Single-node execution owner. Sessions serialize their own Log writes.
pub struct Kernel {
    scheduler: Mutex<Option<tokio::task::JoinHandle<()>>>,
    /// The task that follows what the store applies.
    following: Mutex<Option<tokio::task::JoinHandle<()>>>,
    pub(crate) deps: Arc<SessionDeps>,
}

/// Current node and Session execution state.
#[derive(serde::Serialize)]
pub struct Status {
    /// Owner's timezone from the selected configuration.
    pub timezone: Tz,
    /// Persistent node identity.
    pub node: NodeId,
    /// The machine this node runs on.
    pub machine: Machine,
    /// Policy observed at the next Round boundary.
    pub safe_mode: bool,
    /// Available profile names; endpoint credentials are never exposed.
    pub profiles: Vec<ProfileName>,
    /// Every Session this node knows, as [`Kernel::sessions`] lists them.
    pub sessions: Vec<Located<SessionStatus>>,
    /// Failure that stopped the Scheduler, if any.
    pub scheduler_stopped: Option<String>,
    /// The Space's control plane as this node has applied it.
    pub control_plane: ControlPlane,
}

/// A Session on this node with its live execution status, which serializes beside the record's own
/// fields.
#[derive(serde::Serialize)]
pub struct SessionStatus {
    /// Durable Session metadata.
    #[serde(flatten)]
    pub session: SessionRecord,
    /// Whether a Run is currently executing.
    pub running: bool,
    /// FIFO position while awaiting a child Run slot, starting at one.
    pub waiting: Option<usize>,
    /// Storage failure that stopped this actor, if any.
    pub stopped: Option<String>,
}

impl Located<SessionStatus> {
    /// The Session's name.
    pub fn name(&self) -> &SessionName {
        match self {
            Self::Here(status) => &status.session.name,
            Self::Elsewhere(root) => &root.name,
        }
    }

    /// Whether the Session is archived; a root another node holds is listed until it is.
    pub fn archived(&self) -> bool {
        match self {
            Self::Here(status) => status.session.archived_at.is_some(),
            Self::Elsewhere(_) => false,
        }
    }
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
    /// A name or ID did not resolve to a Session to act on.
    #[error(transparent)]
    Lookup(#[from] SessionLookupError),
    /// The requested profile is absent from the node configuration.
    #[error("unknown profile {0}")]
    UnknownProfile(ProfileName),
    /// The requested working directory is not an absolute UTF-8 path.
    #[error(transparent)]
    InvalidWorkingDir(#[from] InvalidWorkingDir),
    /// A backtrack must point at a position that this Session's conversation has recorded.
    #[error("session {session} cannot go back to {to:?}: {reason}")]
    Backtrack {
        /// The Session the owner addressed.
        session: SessionId,
        /// The position the owner pointed at.
        to: LogPos,
        /// Why the position cannot be a target.
        reason: &'static str,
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
    /// Bind capabilities and start unarchived Sessions, plus archived ones a halt still waits for.
    pub async fn start(deps: KernelDeps) -> Result<Self, KernelError> {
        let snapshot = Arc::new(Snapshot::new(deps.store.node().id, &deps)?);
        // Subscribed before the Sessions start, so no change the store applies is missed.
        let applied = deps.store.applied();
        let kernel = Self {
            scheduler: Mutex::new(None),
            following: Mutex::new(None),
            deps: Arc::new(SessionDeps {
                home: deps.home,
                machine: deps.machine,
                store: deps.store,
                clock: deps.clock,
                registry: deps.registry,
                snapshot,
                shutdown: CancellationToken::new(),
                actors: Actors::default(),
                slots: Arc::default(),
                scheduler: crate::scheduler::SchedulerLink::default(),
            }),
        };
        let known = kernel.deps.store.sessions().await?.into_iter();
        for session in known.filter_map(Located::here) {
            if session.archived_at.is_none() {
                kernel.deps.ensure_actor(session);
            }
        }
        // An archived Session runs once more when a halt still waits for it: the host last stopped
        // before its actor took the halt, or the control plane archived its root since.
        crate::subtree::wake_archived(&kernel.deps).await?;
        *lock(&kernel.following) = Some(following::start(kernel.deps.clone(), applied));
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
    pub async fn delivery_failures(&self, key: &str) -> Result<Vec<DeliveryStatus>, KernelError> {
        let failures = self.deps.store.delivery_failures(key).await?;
        let mut result = Vec::with_capacity(failures.len());
        for settlement in failures {
            let id = settlement.delivery.session;
            let session = self
                .deps
                .store
                .session(id)
                .await?
                .ok_or(StoreError::UnknownSession(id))?;
            result.push(DeliveryStatus {
                settlement,
                session: session.reference(),
            });
        }
        Ok(result)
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

    /// Subscribe to a Session's newly committed facts; the Log remains the durable source.
    ///
    /// The subscription ends once the Session is archived and has stopped, so for such a Session
    /// it ends at once. One with something left to do gets its actor here if it has none yet, such
    /// as a child whose parent's commit is still waking it; once the kernel is shutting down it
    /// gets none, and the subscription ends at once too.
    pub async fn subscribe(
        &self,
        session: SessionId,
    ) -> Result<broadcast::Receiver<Entry>, KernelError> {
        let Some(actor) = self.deps.actor(session).await? else {
            let (_, ended) = broadcast::channel(1);
            return Ok(ended);
        };
        actor.ensure_serving()?;
        Ok(actor.entries.subscribe())
    }

    /// Signal the Run a Session is executing now, whose actor settles its work before it ends;
    /// returns whether there was one.
    ///
    /// Fails with `SessionStopped` when a failure stopped the Session.
    pub fn cancel(&self, session: SessionId) -> Result<bool, KernelError> {
        let Some(actor) = self.deps.actors.get(session) else {
            return Ok(false);
        };
        actor.ensure_serving()?;
        Ok(actor.cancel_run())
    }

    /// Change the policy observed at the next Round boundary.
    pub async fn set_safe_mode(&self, enabled: bool) -> Result<(), KernelError> {
        Ok(self.deps.store.set_safe_mode(enabled).await?)
    }

    /// A Session's live execution status from its actor and the child slot queue.
    fn session_status(&self, session: SessionRecord) -> SessionStatus {
        let actor = self.deps.actors.get(session.id);
        SessionStatus {
            waiting: self.deps.slots.position(session.id),
            running: actor.as_ref().is_some_and(|actor| actor.running()),
            stopped: actor.and_then(|actor| actor.stopped()),
            session,
        }
    }

    /// Every Session this node knows, in name order: those it holds, archived ones included, and
    /// the unarchived roots other nodes hold.
    pub async fn sessions(&self) -> Result<Vec<Located<SessionStatus>>, KernelError> {
        let known = self.deps.store.sessions().await?.into_iter();
        let mut sessions: Vec<_> = known
            .map(|session| session.map(|here| self.session_status(here)))
            .collect();
        sessions.sort_by(|a, b| a.name().cmp(b.name()));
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
        for actor in self.deps.actors.all() {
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
        let following = lock(&self.following).take();
        if let Some(task) = following
            && let Err(error) = task.await
        {
            failure = Some(KernelError::TaskFailed(format!(
                "following the control plane: {error}"
            )));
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
