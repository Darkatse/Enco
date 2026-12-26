//! What the kernel does as the store changes, whichever node or task wrote to it.
use crate::{SessionChange, SessionChanges, session::SessionDeps};
use std::sync::Arc;
use tokio::{sync::watch, task::JoinHandle};

/// Follow the store until the kernel shuts down.
///
/// A Session that got an input looks at its Inbox, the actors change with who holds the trees, and
/// the registry tries to catch up with a new registration. The registry follows beside the
/// Sessions: a catch-up may take long, and an input does not wait for it.
pub(super) fn start(
    deps: Arc<SessionDeps>,
    inputs: SessionChanges,
    applied: watch::Receiver<Option<u64>>,
) -> JoinHandle<()> {
    let registrations = crate::registry::follow_applied(
        deps.registry.clone(),
        applied.clone(),
        deps.shutdown.clone(),
    );
    tokio::spawn(async move {
        tokio::join!(
            deps.shutdown
                .run_until_cancelled(follow_sessions(&deps, inputs, applied)),
            registrations
        );
    })
}

/// Wake each Session that `inputs` tells of, and see to every actor when it may be any or the
/// control plane was `applied`, which says who holds each tree.
///
/// A read that fails is logged and leaves the input in the Inbox, where the Session's next wake
/// finds it.
async fn follow_sessions(
    deps: &Arc<SessionDeps>,
    mut inputs: SessionChanges,
    mut applied: watch::Receiver<Option<u64>>,
) {
    loop {
        let changed = tokio::select! {
            changed = inputs.next() => changed,
            Ok(()) = applied.changed() => SessionChange::Any,
        };
        let seen_to = match changed {
            SessionChange::One(session) => deps.wake(session).await,
            SessionChange::Any => deps.update_actors().await,
        };
        if let Err(error) = seen_to {
            tracing::error!(%error, "a Session was not woken to look at its Inbox");
        }
    }
}
