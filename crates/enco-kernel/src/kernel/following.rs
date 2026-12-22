//! What the kernel does each time this node has applied more of the Space's control plane,
//! whichever node sent the commands.
use crate::{session::SessionDeps, subtree};
use std::sync::Arc;
use tokio::{sync::watch, task::JoinHandle};

/// Follow what the store applies until the kernel shuts down: the Sessions of an archived root
/// stop, and the registry tries to catch up with a new registration.
///
/// The two follow side by side: a catch-up may take long, and an archive does not wait for it.
pub(super) fn start(
    deps: Arc<SessionDeps>,
    applied: watch::Receiver<Option<u64>>,
) -> JoinHandle<()> {
    let registrations = crate::registry::follow_applied(
        deps.registry.clone(),
        applied.clone(),
        deps.shutdown.clone(),
    );
    tokio::spawn(async move {
        tokio::join!(follow_archives(&deps, applied), registrations);
    })
}

/// Wake the archived Sessions that have a halt to take after every change the store applies.
///
/// This is how the holder of a root follows its archive. A read that fails is logged, and the
/// next change reads again.
async fn follow_archives(deps: &Arc<SessionDeps>, mut applied: watch::Receiver<Option<u64>>) {
    let following = async {
        while applied.changed().await.is_ok() {
            if let Err(error) = subtree::wake_archived(deps).await {
                tracing::error!(%error, "archived Sessions were not woken to stop; the next change the store applies retries");
            }
        }
    };
    deps.shutdown.run_until_cancelled(following).await;
}
