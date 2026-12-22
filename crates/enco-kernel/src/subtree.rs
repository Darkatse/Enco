//! Halting and archiving a Session with every Session under it, and waiting until each has taken
//! the halt.
//!
//! The store writes the halts, and an archive with them, in one transaction; the actors then take
//! them. Only the Sessions a call halted are waited for: one archived before is left to whoever
//! archived it.
use crate::{
    Halted, KernelError, StoreError,
    session::{SessionDeps, SessionHandle},
};
use enco_core::*;
use std::sync::Arc;

/// Halt the unarchived subtree under `top`, and wait until each Session has taken the halt or its
/// actor has ended.
///
/// The halt comes from `source`, and says that `by` halted the subtree, or the owner when there
/// is none.
pub(crate) async fn halt(
    deps: &Arc<SessionDeps>,
    top: SessionId,
    source: EventSource,
    by: Option<SessionRef>,
) -> Result<Halted, KernelError> {
    let at = deps.clock.now();
    let sessions = deps.store.halt_subtree(top, source, by, at).await?;
    let (halted, _) = take_halts(deps, sessions).await?;
    Ok(halted)
}

/// Archive `top` with its unarchived subtree, and wait until the actor of each has ended.
///
/// The control plane archives a root, which only the owner asks for; this node archives a child,
/// for `by` or for the owner when there is none.
pub(crate) async fn archive(
    deps: &Arc<SessionDeps>,
    top: SessionId,
    by: Option<SessionRef>,
) -> Result<Halted, KernelError> {
    let session = deps
        .store
        .session(top)
        .await?
        .ok_or(KernelError::UnknownSession(top))?;
    let at = deps.clock.now();
    let sessions = if session.parent.is_none() {
        deps.store.archive_root(CommandId::new(), top, at).await?
    } else {
        deps.store.archive_child(top, by, at).await?
    };
    let (halted, actors) = take_halts(deps, sessions).await?;
    for actor in actors {
        actor.ended.cancelled().await;
    }
    Ok(halted)
}

/// Wake every archived Session that has not taken the halt of its archive.
///
/// No caller is there to wake it when the control plane wrote the halt, as this node applied a
/// root's archive, or when the host last stopped before the Session's actor took it.
pub(crate) async fn wake_archived(deps: &Arc<SessionDeps>) -> Result<(), StoreError> {
    for session in deps.store.archived_to_halt().await? {
        deps.wake(session).await?;
    }
    Ok(())
}

/// Wake `sessions`, for each of which a halt waits, and wait until each has taken it or its actor
/// has ended; returns with them the actors there are.
async fn take_halts(
    deps: &Arc<SessionDeps>,
    sessions: Vec<SessionRef>,
) -> Result<(Halted, Vec<Arc<SessionHandle>>), KernelError> {
    let mut actors = Vec::new();
    for session in &sessions {
        let actor = deps.actor(session.id).await?;
        if let Some(actor) = &actor {
            actor.wake();
        }
        actors.push(actor);
    }
    let mut halt_pending = Vec::new();
    for (session, actor) in sessions.iter().zip(&actors) {
        if !halt_taken(deps, session.id, actor.as_deref()).await? {
            halt_pending.push(session.clone());
        }
    }
    let halted = Halted {
        sessions,
        halt_pending,
    };
    Ok((halted, actors.into_iter().flatten().collect()))
}

/// Wait until no halt waits for `session` any more, or `actor` has ended; whether none waits.
///
/// Without an actor there is nothing to wait for: the Session has taken its halt and is done, or
/// the kernel is shutting down and nothing takes it.
async fn halt_taken(
    deps: &SessionDeps,
    session: SessionId,
    actor: Option<&SessionHandle>,
) -> Result<bool, StoreError> {
    let Some(actor) = actor else {
        return Ok(!deps.store.halt_waits(session).await?);
    };
    // An actor takes a halt with a commit, which it tells after the Inbox shows it.
    let mut committed = actor.entries.subscribe();
    loop {
        // Asked before the Inbox is read: once it has ended, what waits then stays.
        let ended = actor.ended.is_cancelled();
        if !deps.store.halt_waits(session).await? {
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
