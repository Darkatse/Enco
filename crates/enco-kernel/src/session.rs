mod actors;
mod admission;
mod commit;
mod tail;

use crate::{
    Clock, KernelError, RegistryError, Store, StoreError, limits::SESSION_BROADCAST_CAPACITY,
    recovery::Interrupted, snapshot::Snapshot,
};
pub(crate) use actors::Actors;
use enco_core::*;
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, MutexGuard},
};
use tail::LogTail;
use tokio::{
    sync::{Notify, broadcast},
    task::JoinHandle,
};
use tokio_util::sync::CancellationToken;

pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// What the kernel's own tasks share: the ports, and the state the Sessions running here have in
/// common.
pub(crate) struct SessionDeps {
    pub home: std::path::PathBuf,
    pub store: Arc<dyn Store>,
    pub clock: Arc<dyn Clock>,
    pub registry: Arc<crate::Registry>,
    pub snapshot: Arc<Snapshot>,
    pub shutdown: CancellationToken,
    pub actors: Actors,
    pub slots: Arc<crate::child_slots::ChildSlots>,
    pub scheduler: crate::scheduler::SchedulerLink,
}

impl SessionDeps {
    /// Whether a command that supersedes the inputs before it, a backtrack or a halt, waits in the
    /// Session's Inbox.
    async fn inputs_superseded(&self, session: SessionId) -> Result<bool, StoreError> {
        let pending = self.store.pending(session).await?;
        Ok(pending.iter().any(|event| event.body.supersedes_inputs()))
    }
}

/// A Session's actor, as the rest of the kernel reaches it.
pub(crate) struct SessionHandle {
    pub id: SessionId,
    wake: Notify,
    /// Every entry the actor commits, once the store holds it.
    pub entries: broadcast::Sender<Entry>,
    /// Cancels the Run going now; none between Runs.
    run_cancel: Mutex<Option<CancellationToken>>,
    stopped: Mutex<Option<String>>,
    /// Cancelled once the actor has ended, for whatever reason: archived, shut down, stopped by a
    /// failure or panicked. It takes nothing from its Inbox after that.
    pub ended: CancellationToken,
    pub task: Mutex<Option<JoinHandle<()>>>,
}

impl SessionHandle {
    fn start(session: SessionRecord, deps: Arc<SessionDeps>) -> Arc<Self> {
        let handle = Arc::new(Self {
            id: session.id,
            wake: Notify::new(),
            entries: broadcast::channel(SESSION_BROADCAST_CAPACITY).0,
            run_cancel: Mutex::new(None),
            stopped: Mutex::new(None),
            ended: CancellationToken::new(),
            task: Mutex::new(None),
        });
        let task_handle = handle.clone();
        let task = tokio::spawn(async move {
            // Declared first, so it is dropped last; a panic drops it too.
            let _ended = task_handle.ended.clone().drop_guard();
            let mut actor = SessionActor {
                session,
                deps,
                handle: task_handle,
                tail: LogTail::default(),
                next: 1,
                delivery: DeliveryProjection::default(),
            };
            if let Err(stop) = actor.serve().await {
                tracing::error!(session = %actor.session.id, error = %stop.reason, "Session stopped");
                *lock(&actor.handle.stopped) = Some(stop.reason);
            }
            if actor.session.archived_at.is_some() && actor.handle.stopped().is_none() {
                actor.deps.actors.forget(actor.session.id);
            }
        });
        *lock(&handle.task) = Some(task);
        handle
    }

    /// Why a failure stopped the actor; none while it runs, and when it ended otherwise.
    pub fn stopped(&self) -> Option<String> {
        lock(&self.stopped).clone()
    }

    /// Fails with `SessionStopped` when a failure stopped the actor.
    pub fn ensure_serving(&self) -> Result<(), KernelError> {
        match self.stopped() {
            Some(reason) => Err(KernelError::SessionStopped(self.id, reason)),
            None => Ok(()),
        }
    }

    /// Whether the actor is executing a Run now.
    pub fn running(&self) -> bool {
        lock(&self.run_cancel).is_some()
    }

    /// Signal the Run going now, which settles its work before it ends; whether there was one.
    pub fn cancel_run(&self) -> bool {
        let run = lock(&self.run_cancel);
        if let Some(run) = run.as_ref() {
            run.cancel();
        }
        run.is_some()
    }

    /// Have the actor look at its Inbox.
    ///
    /// It takes what waits there at its next boundary; a command that supersedes the inputs before
    /// it also stops the Run going now.
    pub fn wake(&self) {
        self.wake.notify_one();
    }
}

/// Why a `SessionActor` task stopped: an owner could not commit its state, or a task it waits on
/// failed.
///
/// Only the reason is kept, as the status and the log show it.
pub(crate) struct ActorStop {
    pub(crate) reason: String,
}

impl From<StoreError> for ActorStop {
    fn from(error: StoreError) -> Self {
        Self {
            reason: error.to_string(),
        }
    }
}

impl From<RegistryError> for ActorStop {
    fn from(error: RegistryError) -> Self {
        Self {
            reason: error.to_string(),
        }
    }
}

impl From<KernelError> for ActorStop {
    fn from(error: KernelError) -> Self {
        Self {
            reason: error.to_string(),
        }
    }
}

pub(crate) struct SessionActor {
    pub session: SessionRecord,
    pub deps: Arc<SessionDeps>,
    pub handle: Arc<SessionHandle>,
    pub tail: LogTail,
    pub next: u64,
    /// What the committed Log hands to its reply destination, folded up to its last entry.
    pub delivery: DeliveryProjection,
}

impl SessionActor {
    async fn serve(&mut self) -> Result<(), ActorStop> {
        let entries = crate::reach::read_back(self.deps.store.as_ref(), self.session.id, |end| {
            crate::reach::earliest([tail::reach(end), DeliveryProjection::reach(end)])
        })
        .await?;
        for entry in &entries {
            self.delivery.step(entry);
        }
        self.next = entries
            .iter()
            .rev()
            .find(|e| e.pos.epoch == self.session.binding.epoch)
            .map_or(1, |e| e.pos.seq.0 + 1);
        self.tail = LogTail::new(entries);
        if let Some(interrupted) = Interrupted::find(self.tail.entries()) {
            // A call that offered a registration reads how the control plane decided it; the
            // decision is there even though the call's result was never recorded.
            let mut decided = BTreeMap::new();
            for call in interrupted.effects() {
                let command = CommandId::tool_call(call);
                if let Some(decision) = self.deps.store.registration_decision(command).await? {
                    decided.insert(call, decision);
                }
            }
            self.commit(interrupted.close(&decided), None).await?;
        }
        loop {
            if self.deps.shutdown.is_cancelled() {
                return Ok(());
            }
            self.session = self
                .deps
                .store
                .committed_session(self.session.id)
                .await?
                .ok_or(crate::StoreError::UnknownSession(self.session.id))?;
            let pending = self.deps.store.pending(self.session.id).await?;
            if let Some(last) = pending
                .iter()
                .rposition(|event| event.body.supersedes_inputs())
            {
                let consumed = pending
                    .into_iter()
                    .take(last + 1)
                    .map(|event| EntryBody::EventConsumed { event })
                    .collect();
                self.commit(consumed, None).await?;
                if self.session.archived_at.is_some() {
                    return Ok(());
                }
                continue;
            }
            // Commands that leave the inputs are consumed on their own; the inputs before them
            // wait for the next Run.
            if pending.iter().any(|event| event.body.leaves_inputs()) {
                let consumed = pending
                    .into_iter()
                    .filter(|event| event.body.leaves_inputs())
                    .map(|event| EntryBody::EventConsumed { event })
                    .collect();
                self.commit(consumed, None).await?;
                continue;
            }
            if self.session.archived_at.is_some() {
                return Ok(());
            }
            if pending.is_empty() && !crate::transcript::backtracked_to_input(self.tail.entries()) {
                tokio::select! {
                    _ = self.handle.wake.notified() => {},
                    _ = self.deps.shutdown.cancelled() => return Ok(()),
                }
                continue;
            }
            let permit = if self.session.parent.is_some() {
                let Some(permit) = self.child_permit().await? else {
                    continue;
                };
                Some(permit)
            } else {
                None
            };
            let token = self.deps.shutdown.child_token();
            *lock(&self.handle.run_cancel) = Some(token.clone());
            let result = self.run_until_superseded(token).await;
            *lock(&self.handle.run_cancel) = None;
            drop(permit);
            result?;
        }
    }

    /// Execute a Run, and cancel it once a command that supersedes the inputs before it waits.
    ///
    /// The Inbox decides this, not whoever wrote the command: one the actor has taken is no longer
    /// there, so it never stops a later Run.
    async fn run_until_superseded(&mut self, token: CancellationToken) -> Result<(), ActorStop> {
        let superseded = superseded(self.deps.clone(), self.handle.clone());
        let mut run = std::pin::pin!(self.run(token.clone()));
        tokio::select! {
            result = &mut run => result,
            // A read that fails stops the actor, once the Run has settled its work too.
            superseded = superseded => {
                token.cancel();
                run.await?;
                superseded.map_err(ActorStop::from)
            }
        }
    }
}

/// Wait until a wake finds a command that supersedes the inputs before it in the actor's Inbox.
///
/// The Run looks at its Inbox itself as it starts; a wake after that is kept until it is taken
/// here.
async fn superseded(deps: Arc<SessionDeps>, handle: Arc<SessionHandle>) -> Result<(), StoreError> {
    loop {
        handle.wake.notified().await;
        if deps.inputs_superseded(handle.id).await? {
            return Ok(());
        }
    }
}
