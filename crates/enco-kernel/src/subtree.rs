use crate::{
    Clock, Halted, KernelError, SessionLookupError, Store, StoreError,
    session::{SessionDeps, SessionHandle, lock},
};
use enco_core::*;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock, Weak},
};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

pub(crate) struct Subtrees {
    pub store: Arc<dyn Store>,
    pub clock: Arc<dyn Clock>,
    pub sessions: Arc<Mutex<HashMap<SessionId, Arc<SessionHandle>>>>,
    pub deps: OnceLock<Weak<SessionDeps>>,
}

impl Subtrees {
    /// Halt the unarchived subtree under `top`, archive it when asked, and wait for its actors.
    ///
    /// The halt is recorded where the archive of `top` is: a root's archive by the control
    /// plane, which no one but the owner asks for; a halt, or a child's archive, by this node,
    /// with `source` and `by` saying who asked.
    pub async fn stop(
        &self,
        top: SessionId,
        source: EventSource,
        by: Option<SessionRef>,
        archive: bool,
    ) -> Result<Halted, KernelError> {
        let session = self
            .store
            .session(top)
            .await?
            .ok_or(KernelError::UnknownSession(top))?;
        let root = SessionRef {
            id: session.id,
            name: session.name,
        };
        let at = self.clock.now();
        let sessions = if archive && session.parent.is_none() {
            // The record of a root's archive names no one: only the owner archives a root.
            self.store.archive_root(CommandId::new(), top, at).await?
        } else {
            let halt = Halt {
                root: root.clone(),
                by,
            };
            if archive {
                self.store.archive_child(top, source, halt, at).await?
            } else {
                self.store.halt_subtree(top, source, halt, at).await?
            }
        };
        let mut handles = Vec::new();
        if sessions.is_empty() {
            if let Some(handle) = lock(&self.sessions).get(&root.id).cloned() {
                handles.push((root, handle));
            }
        } else {
            for session in &sessions {
                if let Some(handle) = self.actor(session).await? {
                    handles.push((session.clone(), handle));
                }
            }
        }
        signal(&handles);
        let mut stopped = Vec::new();
        for (session, handle) in handles {
            if !self.wait(&handle).await? {
                stopped.push(session);
                continue;
            }
            if archive {
                let task = lock(&handle.task).take();
                if let Some(task) = task {
                    task.await
                        .map_err(|error| KernelError::TaskFailed(error.to_string()))?;
                }
            }
        }
        Ok(Halted { sessions, stopped })
    }

    /// The Session's actor, started when it has none; none when the kernel is shutting down.
    async fn actor(&self, session: &SessionRef) -> Result<Option<Arc<SessionHandle>>, KernelError> {
        if let Some(handle) = lock(&self.sessions).get(&session.id).cloned() {
            return Ok(Some(handle));
        }
        let record = self
            .store
            .session(session.id)
            .await?
            .ok_or(KernelError::UnknownSession(session.id))?;
        Ok(self
            .deps
            .get()
            .and_then(Weak::upgrade)
            .and_then(|deps| deps.ensure_actor(record)))
    }

    /// Give every Session a halt waits for an actor, signal its Run and wake it.
    ///
    /// A halt waits in an Inbox without a caller to signal its Session when the control plane
    /// wrote it, as this node applied a root's archive, or when the host stopped before the
    /// caller got to. The actor then takes the halt as [`Subtrees::stop`] has it taken.
    pub async fn signal_halted(&self) -> Result<(), KernelError> {
        let mut handles = Vec::new();
        for session in self.store.halted().await? {
            if let Some(handle) = self.actor(&session).await? {
                handles.push((session, handle));
            }
        }
        signal(&handles);
        Ok(())
    }

    /// Wait until no halt waits in this Session's Inbox; false when its actor stopped instead.
    async fn wait(&self, handle: &SessionHandle) -> Result<bool, KernelError> {
        loop {
            let changed = handle.changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            if lock(&handle.stopped).is_some() {
                return Ok(false);
            }
            if quiescent(self.store.as_ref(), handle.id).await? {
                return Ok(true);
            }
            changed.await;
        }
    }

    pub async fn child(
        &self,
        owner: SessionId,
        short: &str,
        archive: bool,
    ) -> Result<Halted, KernelError> {
        let parent = self
            .store
            .session(owner)
            .await?
            .ok_or(KernelError::UnknownSession(owner))?;
        let name = parent.name.child(short).map_err(SessionLookupError::from)?;
        let child = self
            .store
            .session_by_name(&name)
            .await?
            .ok_or_else(|| SessionLookupError::Unknown(name.to_string()))?;
        let by = SessionRef {
            id: parent.id,
            name: parent.name,
        };
        self.stop(child.id, EventSource::Parent, Some(by), archive)
            .await
    }
}

/// Signal the Sessions a halt waits for after every change the store applies, until `shutdown`.
///
/// This is how the holder of a root follows its archive, whichever node asked for it. A read
/// that fails is logged, and the next change reads again.
pub(crate) async fn follow(
    subtrees: Arc<Subtrees>,
    mut applied: watch::Receiver<Option<u64>>,
    shutdown: CancellationToken,
) {
    let following = async {
        while applied.changed().await.is_ok() {
            if let Err(error) = subtrees.signal_halted().await {
                tracing::error!(%error, "halted Sessions were not signalled; the next change the store applies retries");
            }
        }
    };
    shutdown.run_until_cancelled(following).await;
}

/// Cancel each Session's Run and wake its actor, so the halt waiting in its Inbox is taken.
fn signal(handles: &[(SessionRef, Arc<SessionHandle>)]) {
    for (_, handle) in handles {
        if let Some(token) = lock(&handle.run_cancel).as_ref() {
            token.cancel();
        }
        handle.wake.notify_one();
    }
}

/// Whether no halt waits in this Session's Inbox.
///
/// An actor recovers before it serves and consumes a halt only between Runs, so once none waits,
/// every Run a halt stopped has ended.
pub(crate) async fn quiescent(store: &dyn Store, session: SessionId) -> Result<bool, StoreError> {
    Ok(!store
        .pending(session)
        .await?
        .iter()
        .any(|event| matches!(event.body, EventBody::Halt(..))))
}
