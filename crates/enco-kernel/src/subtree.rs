//! Halting and archiving a Session with every Session under it, and waiting until each has taken
//! the halt.
//!
//! The store writes the halts, those of an archive with it, in one transaction, and the actors then
//! take them. Who is waited for is read from what was written: a Session that an earlier archive
//! took was given no other halt, and is left to whoever archived it.
use crate::{
    Halted, KernelError, LostContact, SessionArchived, StoreError,
    session::{SessionDeps, SessionHandle},
};
use enco_core::*;
use std::sync::Arc;

/// Halt the unarchived subtree under `top`, a child on this node, for `parent`, and wait as
/// [`halted`] does.
pub(crate) async fn halt(
    deps: &Arc<SessionDeps>,
    top: SessionRef,
    parent: SessionRef,
) -> Result<Halted, KernelError> {
    let halt = Event {
        id: EventId::new(),
        session: top.id,
        source: EventSource::Parent,
        body: EventBody::Halt(Halt {
            root: top.clone(),
            by: Some(parent),
        }),
        received_at: deps.clock.now(),
    };
    let accepted = deps.store.accept(std::slice::from_ref(&halt), None).await?;
    if accepted[0].refused() {
        return Err(SessionArchived::here(top).into());
    }
    halted(deps, top.id, halt.id).await
}

/// Archive `top`, a child on this node, with its unarchived subtree for `parent`, and wait as
/// [`archived`] does.
pub(crate) async fn archive(
    deps: &Arc<SessionDeps>,
    top: SessionId,
    parent: SessionRef,
) -> Result<Halted, KernelError> {
    let at = deps.clock.now();
    deps.store.archive(top, Some(parent), at).await??;
    archived(deps, top).await
}

/// The Sessions that `halt`, given to `top`, halted on this node, which holds the tree, once each has
/// taken it or its actor has ended.
pub(crate) async fn halted(
    deps: &Arc<SessionDeps>,
    top: SessionId,
    halt: EventId,
) -> Result<Halted, KernelError> {
    Ok(await_halts(deps, top, halt).await?.0)
}

/// The Sessions that the archive of `top` halted on this node, which holds the tree, once the actor
/// of each has ended.
pub(crate) async fn archived(
    deps: &Arc<SessionDeps>,
    top: SessionId,
) -> Result<Halted, KernelError> {
    let (halted, actors) = await_halts(deps, top, EventId::archive_halt(top)).await?;
    for actor in actors {
        actor.ended.cancelled().await;
    }
    Ok(halted)
}

/// Wait until each Session of the subtree under `top` that was given `halt` has taken it or its
/// actor has ended; returns with them the actors there are.
async fn await_halts(
    deps: &Arc<SessionDeps>,
    top: SessionId,
    halt: EventId,
) -> Result<(Halted, Vec<Arc<SessionHandle>>), KernelError> {
    let sessions = deps.store.halted(top, halt).await?;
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
        lost_contact: None,
    };
    Ok((halted, actors))
}

/// The Sessions that `halt`, given to `top`, halted on this node, and which of them have not taken
/// it by now, for this node `lost` contact.
pub(crate) async fn halted_so_far(
    deps: &SessionDeps,
    top: SessionId,
    halt: EventId,
    lost: Option<LostContact>,
) -> Result<Halted, KernelError> {
    let sessions = deps.store.halted(top, halt).await?;
    let mut halt_pending = Vec::new();
    for session in &sessions {
        if deps.store.halt_waits(session.id).await? {
            halt_pending.push(session.clone());
        }
    }
    Ok(Halted {
        sessions,
        lost_contact: lost.filter(|_| !halt_pending.is_empty()),
        halt_pending,
    })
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
