//! What the kernel does as the store changes, whichever node or task wrote to it.
use crate::{SessionChange, SessionChanges, session::SessionDeps};
use std::sync::Arc;
use tokio::{sync::watch, task::JoinHandle};

/// Follow the store until the kernel shuts down: a Session that got an input looks at its Inbox,
/// and the registry tries to catch up with a new registration.
///
/// The two follow side by side: a catch-up may take long, and an input does not wait for it.
pub(super) fn start(
    deps: Arc<SessionDeps>,
    inputs: SessionChanges,
    applied: watch::Receiver<Option<u64>>,
) -> JoinHandle<()> {
    let registrations =
        crate::registry::follow_applied(deps.registry.clone(), applied, deps.shutdown.clone());
    tokio::spawn(async move {
        tokio::join!(
            deps.shutdown
                .run_until_cancelled(follow_inputs(&deps, inputs)),
            registrations
        );
    })
}

/// Wake each Session that `inputs` tells of, and every one when it may be any.
///
/// A read that fails is logged and leaves the input in the Inbox, where the Session's next wake
/// finds it.
async fn follow_inputs(deps: &Arc<SessionDeps>, mut inputs: SessionChanges) {
    loop {
        let woken = match inputs.next().await {
            SessionChange::One(session) => deps.wake(session).await,
            SessionChange::Any => deps.wake_all().await,
        };
        if let Err(error) = woken {
            tracing::error!(%error, "a Session was not woken to look at its Inbox");
        }
    }
}
