//! The registry's reading of this node's secrets: the view follows the store's publication, and
//! says what in the configuration reads which secret here.
//!
//! Admission never reads secrets; whether a secret is open is a fact of the view alone.
use super::*;
use crate::{OpenSecrets, Variable, VariableName};
use std::collections::BTreeSet;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

impl View {
    /// Each endpoint in effect on this node that names a secret, with the secret, in endpoint
    /// order.
    pub fn endpoint_secrets(&self) -> impl Iterator<Item = (&str, &SecretName)> {
        self.config
            .kernel
            .endpoints()
            .filter(|endpoint| self.exports.in_effect(endpoint))
            .filter_map(|endpoint| {
                Some((endpoint.name.as_str(), endpoint.settings.secret.as_ref()?))
            })
    }

    /// Each registered variable that names a secret, with the secret, in variable order.
    pub fn variable_secrets(&self) -> impl Iterator<Item = (&VariableName, &SecretName)> {
        self.config.kernel.environment.secrets()
    }

    /// The registered variables, each as a process started on this node was given it when this
    /// view was built, in name order.
    pub fn variables(&self) -> Vec<Variable> {
        self.config.kernel.environment.describe(self.exports.open())
    }
}

impl Registry {
    /// Publish the view again unless it was built from the publication the secrets store holds
    /// now; once this returns, the published view reflects that publication.
    ///
    /// Fails when committed facts cannot form a view; the view then stays as last published.
    pub async fn refresh_secrets(&self) -> Result<(), RegistryError> {
        let mut state = self.state.lock().await;
        if self.view().exports.built_from(&self.deps.secrets.current()) {
            return Ok(());
        }
        self.publish(&mut state)
    }
}

/// Why code under `plugin` that reads `secrets` cannot run with `open`: one cause for each of
/// them that is not open, in name order.
pub(super) fn missing(
    plugin: &PluginName,
    secrets: &BTreeSet<SecretName>,
    open: &OpenSecrets,
) -> Vec<Cause> {
    secrets
        .iter()
        .filter(|secret| open.get(secret).is_none())
        .map(|secret| Cause::Secret {
            plugin: plugin.clone(),
            secret: secret.clone(),
        })
        .collect()
}

/// The task that publishes the view again whenever this node's open secrets change.
#[derive(Default)]
pub(super) struct Following {
    stop: CancellationToken,
    task: std::sync::Mutex<Option<JoinHandle<()>>>,
}

impl Following {
    /// Follow `secrets`, whose current set the published view already reflects, for `registry`.
    ///
    /// The task holds the registry weakly, so it never keeps it alive; it ends when stopped or
    /// once the registry is gone.
    pub fn start(
        &self,
        registry: std::sync::Weak<Registry>,
        mut secrets: watch::Receiver<Arc<OpenSecrets>>,
    ) {
        let stopped = self.stop.clone();
        let task = tokio::spawn(async move {
            loop {
                tokio::select! {
                    biased;
                    () = stopped.cancelled() => return,
                    changed = secrets.changed() => if changed.is_err() { return },
                }
                let Some(registry) = registry.upgrade() else {
                    return;
                };
                if let Err(error) = registry.refresh_secrets().await {
                    tracing::error!(%error, "view not published after the secrets changed");
                }
            }
        });
        *self.task() = Some(task);
    }

    fn task(&self) -> std::sync::MutexGuard<'_, Option<JoinHandle<()>>> {
        self.task
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Signal the task to stop, and wait until it has, after any publication in progress.
    pub async fn stop(&self) -> Result<(), tokio::task::JoinError> {
        self.stop.cancel();
        let task = self.task().take();
        match task {
            Some(task) => task.await,
            None => Ok(()),
        }
    }
}

impl Drop for Following {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}
