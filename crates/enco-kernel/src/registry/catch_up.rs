//! Catching up: this node moves to the target of the accepted registrations it has not
//! followed through, once the target is admitted here.
//!
//! The node always runs something it admitted, so a node the target does not suit stays where
//! it is, and says why.
use super::target::{Brought, Target};
use super::*;

/// Why this node stays where it is while a later registration is accepted.
#[derive(Debug, Clone)]
pub struct Behind {
    /// The latest registration accepted when the node last tried to follow through it.
    pub latest: RegistrationId,
    /// Why the node did not move to the target through `latest`: its code was not obtained, it
    /// was not admitted here, or it could not be written.
    pub reason: RegistryError,
}

/// When a catch-up is tried.
#[derive(Clone, Copy)]
enum Occasion {
    /// What kept the node back may have changed, so the target is tried whether or not it was
    /// tried before.
    ///
    /// A start, new secrets, a registration this node offered, a rollback, and an apply with
    /// nothing to register are such occasions.
    Renewed,
    /// The control plane applied something here: only a latest registration the node has not
    /// tried to follow through is new.
    Applied,
}

impl State {
    /// The target this node admitted when it offered `latest`, the last registration accepted.
    ///
    /// None when another node offered it, and when this node has changed since.
    fn offered(&self, latest: RegistrationId) -> Option<&Target> {
        let accepted = self.history.get(latest);
        let offer = self.offers.values().find(|offer| {
            accepted == Some(&*offer.registration) && offer.target.expected.references_stand(self)
        })?;
        Some(&offer.target)
    }
}

impl Registry {
    /// The registry's state with the accepted registrations read as the control plane holds
    /// them now; nothing is followed.
    ///
    /// Every operation starts from it: a change is prepared, checked and planned on the latest
    /// registration, whichever one this node has followed through.
    pub(super) async fn read(&self) -> Result<MutexGuard<'_, State>, RegistryError> {
        let mut state = self.state.lock().await;
        state.read(self.deps.store.unfollowed().await?);
        Ok(state)
    }

    /// Try now to move this node to the target of the accepted registrations it has not
    /// followed through, and publish what the node then runs.
    ///
    /// The target is tried whether or not it was tried before: what kept the node back may
    /// have changed. The registry tries by itself when it starts, when the open secrets
    /// change, when a registration it offered is accepted and before a rollback, and the
    /// kernel has it try a registration the control plane applies here. This is for whoever
    /// asks beyond that: an apply that has nothing to register.
    ///
    /// The target's code is obtained and loaded and its new calls are made outside the
    /// registry's lock, and the target is admitted and written while the node is still as it
    /// was read from; when it is not, the target is read again.
    ///
    /// A target that is not taken up leaves the node where it was, running what it ran; why
    /// is kept in the state for the status to show, with the registration that was the latest.
    /// A failure after the write leaves the references written and the view as last
    /// published. Nothing schedules another try.
    ///
    /// Fails with [`RegistryError::Stopped`] when `stop` ended the try while it obtained and
    /// loaded the target's code, which may wait for members this node does not reach. Nothing
    /// is written by then, and nothing is recorded. A stop that comes later lets the try
    /// finish.
    pub async fn catch_up(&self, stop: &CancellationToken) -> Result<(), RegistryError> {
        self.try_latest(Occasion::Renewed, stop).await
    }

    /// Try to follow the latest registration, again for as long as the node changes meanwhile.
    ///
    /// A try that leaves the node behind the latest registration records why, and publishes the
    /// view: the node runs what it ran, and the causes in the view name plugins as that
    /// registration does. A refusal of a target that is no longer the latest by then is of no
    /// account: the target is read again.
    async fn try_latest(
        &self,
        occasion: Occasion,
        stop: &CancellationToken,
    ) -> Result<(), RegistryError> {
        loop {
            let state = self.read().await?;
            let latest = state.latest();
            let tried = |behind: &Behind| Some(behind.latest) == latest;
            if matches!(occasion, Occasion::Applied) && state.behind.as_ref().is_some_and(tried) {
                return Ok(());
            }
            let reason = match self.follow_latest(state, stop).await {
                Ok(()) => return Ok(()),
                Err(RegistryError::NotNext | RegistryError::NodeChanged) => continue,
                Err(RegistryError::Stopped) => return Err(RegistryError::Stopped),
                Err(reason) => reason,
            };
            let mut state = self.state.lock().await;
            if state.latest() != latest {
                continue;
            }
            if let Some(latest) = state.latest_unfollowed() {
                let reason = reason.clone();
                state.behind = Some(Behind { latest, reason });
                self.publish(&mut state)?;
            }
            return Err(reason);
        }
    }

    /// Admit the target of the accepted registrations, as `state` holds them, and move to it.
    ///
    /// A target this node offered was admitted then. A node with nothing left to follow has its
    /// references brought to rest.
    async fn follow_latest(
        &self,
        mut state: MutexGuard<'_, State>,
        stop: &CancellationToken,
    ) -> Result<(), RegistryError> {
        let Some(latest) = state.latest_unfollowed() else {
            state.behind = None;
            // A settling that failed is finished here.
            if state.at_rest() {
                return Ok(());
            }
            return self.settle(&mut state).await;
        };
        let target = match state.offered(latest) {
            Some(target) => target.clone(),
            None => {
                let draft = state.draft(&state.history, latest)?;
                drop(state);
                let candidate = stop
                    .run_until_cancelled(draft.check(&self.deps, &self.state, &Brought::new()))
                    .await
                    .ok_or(RegistryError::Stopped)??;
                self.probe(&candidate.new_calls).await?;
                state = self.state.lock().await;
                candidate.admit(&self.deps, &state).await?
            }
        };
        references::follow(&self.deps, &mut state, target).await?;
        state.behind = None;
        let settled = self.settle(&mut state).await;
        cleanup_artifacts(&self.deps, &state).await;
        settled
    }
}

/// Have `registry` try to catch up now and after every change the store applies, until
/// `shutdown`.
///
/// This is how a node comes to run what another node registered. Only a latest registration the
/// node has not tried to follow through is tried, so other commands the control plane applies
/// do not repeat the probes of a node that stays behind.
///
/// A try in progress when `shutdown` comes ends at once while it obtains and loads the
/// target's code. Past that it is finished first: what a follow writes and what the registry
/// holds stay one.
pub(crate) async fn follow_applied(
    registry: Arc<Registry>,
    mut applied: watch::Receiver<Option<u64>>,
    shutdown: CancellationToken,
) {
    loop {
        match registry.try_latest(Occasion::Applied, &shutdown).await {
            Ok(()) | Err(RegistryError::Stopped) => {}
            Err(error) => tracing::warn!(%error, "this node stays behind the latest registration"),
        }
        tokio::select! {
            biased;
            () = shutdown.cancelled() => return,
            changed = applied.changed() => if changed.is_err() { return },
        }
    }
}
