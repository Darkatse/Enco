mod boundary;
mod commit;
mod held_tree;
mod roam;
mod run;
mod tail;
mod trees;

use crate::{
    Clock, KernelError, RegistryError, Store, StoreError, View, nodes::OtherNodes,
    snapshot::Snapshot,
};
use boundary::AtBoundary;
pub(crate) use boundary::{has_it_go_on, would_act};
use enco_core::*;
pub(crate) use held_tree::{Doubt, HeldTree, NotBegun, TreeState, Working};
use roam::unsettled_roam_of;
use std::sync::{Arc, Mutex, MutexGuard};
use tail::LogTail;
use tokio::{sync::Notify, task::JoinHandle};
use tokio_util::sync::CancellationToken;
pub(crate) use trees::HeldTrees;

pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// What the kernel's own tasks share: the ports, and the state the Sessions running here have in
/// common.
pub(crate) struct SessionDeps {
    pub home: Home,
    pub machine: Machine,
    pub store: Arc<dyn Store>,
    pub clock: Arc<dyn Clock>,
    pub registry: Arc<crate::Registry>,
    pub remote_nodes: Arc<dyn crate::RemoteNodes>,
    pub snapshot: Arc<Snapshot>,
    pub shutdown: CancellationToken,
    pub trees: HeldTrees,
    pub slots: Arc<crate::child_slots::ChildSlots>,
    /// The failure that stopped the Scheduler, if any.
    pub scheduler_stopped: Mutex<Option<String>>,
}

impl SessionDeps {
    /// The Space's other nodes.
    pub async fn other_nodes(&self) -> Result<OtherNodes, StoreError> {
        let here = self.store.node().id;
        Ok(OtherNodes::of(self.store.control_plane().await?, here))
    }

    /// This node as it is now, with what `view` has registered of it.
    pub fn node_description(&self, view: &View) -> NodeDescription {
        NodeDescription {
            node: self.store.node(),
            machine: self.machine.clone(),
            environment: view.variables(),
            readme: view.node.readme.clone(),
        }
    }

    /// The path of the blob at `hash` as the Log and plans hold it: every node that has the blob
    /// finds it there.
    pub fn portable_blob_path(&self, hash: &ContentHash) -> String {
        self.home.portable(&self.store.blob_path(hash))
    }
}

/// A Session's actor, as the rest of the kernel reaches it.
pub(crate) struct SessionHandle {
    pub id: SessionId,
    wake: Notify,
    /// Cancels the Run going now; none between Runs.
    run_cancel: Mutex<Option<CancellationToken>>,
    stopped: Mutex<Option<String>>,
    /// Cancelled once the actor has ended, for whatever reason; it takes nothing from its Inbox
    /// after that.
    ///
    /// Its Session's Log ended, this hold of its tree did, it was shut down, a failure stopped it,
    /// or it panicked.
    pub ended: CancellationToken,
    pub task: Mutex<Option<JoinHandle<()>>>,
}

impl SessionHandle {
    fn start(session: SessionRecord, tree: Arc<HeldTree>, deps: Arc<SessionDeps>) -> Arc<Self> {
        let handle = Arc::new(Self {
            id: session.id,
            wake: Notify::new(),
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
                tree,
                handle: task_handle,
                tail: LogTail::default(),
                next: 1,
                delivery: DeliveryProjection::default(),
            };
            if let Err(ActorStop::Failed(reason)) = actor.serve().await {
                tracing::error!(session = %actor.session.id, error = %reason, "Session stopped");
                *lock(&actor.handle.stopped) = Some(reason.clone());
                if actor.session.parent.is_none() {
                    actor.tree.root_failed(&reason);
                }
            }
            if actor.session.log_ended && actor.handle.stopped().is_none() {
                actor.tree.forget(actor.session.id);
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

/// Why a `SessionActor` task stopped before its Session's Log ended.
pub(crate) enum ActorStop {
    /// The hold of the tree it served has ended: another node holds the tree, so what the actor was
    /// about to write is no part of it.
    ///
    /// Or the kernel shuts down while this node may not write to the tree, and what the actor was
    /// about to write is lost as in a crash.
    HoldEnded,
    /// An owner could not commit its state, or a task it waits on failed.
    ///
    /// Only the reason is kept, as the status and the log show it.
    Failed(String),
}

impl From<StoreError> for ActorStop {
    fn from(error: StoreError) -> Self {
        match error {
            // One that could not write for want of contact waited until this hold ended, or the
            // kernel shuts down.
            StoreError::Fenced { .. } | StoreError::OutOfContact => Self::HoldEnded,
            error => Self::Failed(error.to_string()),
        }
    }
}

impl From<Doubt> for ActorStop {
    fn from(Doubt(reason): Doubt) -> Self {
        Self::Failed(reason)
    }
}

impl From<RegistryError> for ActorStop {
    fn from(error: RegistryError) -> Self {
        Self::Failed(error.to_string())
    }
}

impl From<KernelError> for ActorStop {
    fn from(error: KernelError) -> Self {
        match error {
            KernelError::Store(error) => error.into(),
            error => Self::Failed(error.to_string()),
        }
    }
}

pub(crate) struct SessionActor {
    pub session: SessionRecord,
    pub deps: Arc<SessionDeps>,
    /// The tree the Session is in, in the hold this actor serves it in.
    pub tree: Arc<HeldTree>,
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
        self.next = entries.last().map_or(1, |last| last.pos.seq.0 + 1);
        self.tail = LogTail::new(entries);
        self.session = self.committed().await?;
        self.go_on().await?;
        loop {
            if self.tree.stop.is_cancelled() {
                return Ok(());
            }
            self.session = self.committed().await?;
            if self.session.log_ended {
                return Ok(());
            }
            let (does, working) = self.at_boundary().await?;
            match does {
                AtBoundary::EndRun { run, end } => self.end_run(run, end).await?,
                AtBoundary::Supersede(events) | AtBoundary::Consume(events) => {
                    self.consume(events).await?;
                }
                // These begin what they do themselves, a step at a time.
                AtBoundary::Roam(roam) => {
                    drop(working);
                    self.roam(roam).await?;
                }
                AtBoundary::StartRound(_) => {
                    drop(working);
                    self.run().await?;
                }
                AtBoundary::Wait => {
                    drop(working);
                    tokio::select! {
                        _ = self.handle.wake.notified() => {},
                        _ = self.tree.stop.cancelled() => return Ok(()),
                    }
                }
            }
        }
    }

    /// The Session's row as its own Log and what the control plane says of its tree give it now.
    async fn committed(&self) -> Result<SessionRecord, StoreError> {
        let session = self.deps.store.committed_session(self.session.id).await?;
        session.ok_or(StoreError::UnknownSession(self.session.id))
    }
}
