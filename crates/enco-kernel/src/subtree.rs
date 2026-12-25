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
    let sessions = deps.store.halt_subtree(top, source, by, at).await??;
    let (halted, _) = await_halts(deps, sessions).await?;
    Ok(halted)
}

/// Archive `top`, a Session on this node, with its unarchived subtree, and wait until the actor of
/// each has ended.
///
/// It is archived for `by`, or for the owner when there is none.
pub(crate) async fn archive(
    deps: &Arc<SessionDeps>,
    top: SessionId,
    by: Option<SessionRef>,
) -> Result<Halted, KernelError> {
    let sessions = deps.store.archive(top, by, deps.clock.now()).await??;
    let (halted, actors) = await_halts(deps, sessions).await?;
    for actor in actors {
        actor.ended.cancelled().await;
    }
    Ok(halted)
}

/// Wait until each of `sessions`, for which a halt waits, has taken it or its actor has ended;
/// returns with them the actors there are.
async fn await_halts(
    deps: &Arc<SessionDeps>,
    sessions: Vec<SessionRef>,
) -> Result<(Halted, Vec<Arc<SessionHandle>>), KernelError> {
    let mut actors = Vec::new();
    let mut halt_pending = Vec::new();
    for session in &sessions {
        let actor = deps.actor(session.id).await?;
        if !await_halt(deps, session.id, actor.as_deref()).await? {
            halt_pending.push(session.clone());
        }
        actors.extend(actor);
    }
    let halted = Halted {
        sessions,
        halt_pending,
    };
    Ok((halted, actors))
}

/// Wait until no halt waits for `session` any more, or `actor` has ended; whether none waits.
///
/// Without an actor there is nothing to wait for: the Session's Log has ended with its halt, or the
/// kernel is shutting down and nothing takes it.
async fn await_halt(
    deps: &SessionDeps,
    session: SessionId,
    actor: Option<&SessionHandle>,
) -> Result<bool, StoreError> {
    let Some(actor) = actor else {
        return Ok(!deps.store.halt_waits(session).await?);
    };
    // An actor takes a halt with a commit to its Log.
    let mut changes = deps.store.log_changes();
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
            () = changes.wait_for(session) => {}
            () = actor.ended.cancelled() => {}
        }
    }
}
