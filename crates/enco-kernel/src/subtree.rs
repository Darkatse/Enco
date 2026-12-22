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
    /// Each is waited for until it has taken the halt or has ended, and until it has ended when
    /// archiving. Only the Sessions halted here are waited for: one archived before is left to
    /// whoever archived it.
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
        let at = self.clock.now();
        let sessions = if archive && session.parent.is_none() {
            // The record of a root's archive names no one: only the owner archives a root.
            self.store.archive_root(CommandId::new(), top, at).await?
        } else {
            let root = SessionRef {
                id: session.id,
                name: session.name,
            };
            let halt = Halt { root, by };
            if archive {
                self.store.archive_child(top, source, halt, at).await?
            } else {
                self.store.halt_subtree(top, source, halt, at).await?
            }
        };
        let mut actors = Vec::new();
        for session in &sessions {
            actors.push(self.actor(session).await?);
        }
        signal(actors.iter().flatten());
        let mut halt_pending = Vec::new();
        for (session, actor) in sessions.iter().zip(&actors) {
            if !self.halt_taken(session.id, actor.as_deref()).await? {
                halt_pending.push(session.clone());
            }
            if archive && let Some(actor) = actor {
                actor.ended.cancelled().await;
            }
        }
        Ok(Halted {
            sessions,
            halt_pending,
        })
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
    /// wrote it, as this node applied a root's archive, or when the host last stopped before the
    /// Session's actor took it. The actor then takes the halt as [`Subtrees::stop`] has it taken.
    pub async fn signal_halted(&self) -> Result<(), KernelError> {
        let mut actors = Vec::new();
        for session in self.store.halted().await? {
            actors.extend(self.actor(&session).await?);
        }
        signal(&actors);
        Ok(())
    }

    /// Wait until `actor` has taken every halt in the Session's Inbox, or has ended; whether none
    /// waits there any more.
    ///
    /// Without an actor, which none gets once the kernel is shutting down, nothing takes them.
    async fn halt_taken(
        &self,
        session: SessionId,
        actor: Option<&SessionHandle>,
    ) -> Result<bool, StoreError> {
        let Some(actor) = actor else {
            return quiescent(self.store.as_ref(), session).await;
        };
        // An actor takes a halt with a commit, which it tells after the Inbox shows it.
        let mut committed = actor.entries.subscribe();
        loop {
            // Asked before the Inbox is read: once it has ended, what waits then stays.
            let ended = actor.ended.is_cancelled();
            if quiescent(self.store.as_ref(), session).await? {
                return Ok(true);
            }
            if ended {
                return Ok(false);
            }
            tokio::select! {
                // Any commit may be the one, and so may one missed by falling behind.
                _ = committed.recv() => {}
                () = actor.ended.cancelled() => {}
            }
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

/// Cancel each actor's Run and wake it, so it takes the halt waiting in its Inbox.
fn signal<'a>(actors: impl IntoIterator<Item = &'a Arc<SessionHandle>>) {
    for actor in actors {
        if let Some(token) = lock(&actor.run_cancel).as_ref() {
            token.cancel();
        }
        actor.wake.notify_one();
    }
}

/// Whether no halt waits in this Session's Inbox.
///
/// An actor recovers before it serves and consumes a halt only between Runs, so once none waits,
/// every Run a halt stopped has ended.
async fn quiescent(store: &dyn Store, session: SessionId) -> Result<bool, StoreError> {
    Ok(!store
        .pending(session)
        .await?
        .iter()
        .any(|event| matches!(event.body, EventBody::Halt(..))))
}
