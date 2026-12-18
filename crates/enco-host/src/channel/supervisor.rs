//! Connections follow registered settings, usable mapper generations and the secrets they read;
//! an account has one owner.
//!
//! Each account is identified in its own task, the way a connection runs its activity requests:
//! the supervisor starts it, may stop it at any time, and admits what it returns.
use super::*;
mod opening;

use enco_kernel::{OpenSecrets, SecretVersion, Secrets, Store, View};
use opening::{Opened, Opening};
use std::collections::BTreeSet;
use tokio::{sync::watch, task::JoinSet};

/// One account's connection, and what it was started from; a change in any of them replaces it.
#[derive(Clone)]
struct Slot {
    settings: ConnectionSettings,
    route: Result<CodeRef, String>,
    /// What each secret the account reads resolves to here; none for one that is not open.
    secrets: BTreeMap<SecretName, Option<SecretVersion>>,
    current: Current,
}
#[derive(Clone)]
enum Current {
    Opening(Arc<Opening>),
    Running(Arc<Channel>),
    Stopped(Option<ChannelFailure>),
    Duplicate { key: String, owner: String },
    AwaitingSecret(SecretName),
}

/// What each secret `settings` reads resolves to in `open`.
fn resolved(
    settings: &ConnectionSettings,
    open: &OpenSecrets,
) -> BTreeMap<SecretName, Option<SecretVersion>> {
    settings
        .secrets
        .values()
        .map(|secret| (secret.clone(), open.get(secret).map(|open| open.version)))
        .collect()
}

/// Maintains the configured connections and joins each old owner before replacing it.
pub struct ChannelSupervisor {
    current: Arc<Mutex<BTreeMap<String, Slot>>>,
    stop: CancellationToken,
    task: Mutex<Option<JoinHandle<Result<(), ChannelError>>>>,
}

impl ChannelSupervisor {
    /// Follow the registry's active view and this node's open secrets, opening accounts through
    /// their fixed mapper code.
    pub fn start(
        kernel: Arc<Kernel>,
        store: Arc<dyn Store>,
        secrets: &dyn Secrets,
        clock: Arc<dyn Clock>,
        build: crate::status::HostBuild,
        link: Arc<dyn Link>,
    ) -> Self {
        let views = kernel.registry().subscribe();
        let secrets = secrets.subscribe();
        let current = Arc::new(Mutex::new(BTreeMap::new()));
        let stop = CancellationToken::new();
        let mut supervision = Supervision {
            kernel,
            store,
            clock,
            build,
            link,
            current: current.clone(),
            stop: stop.clone(),
            openings: JoinSet::new(),
        };
        let task = tokio::spawn(async move {
            let result = supervision.run(views, secrets).await;
            let stopped = supervision.shutdown().await;
            result.and(stopped)
        });
        Self {
            current,
            stop,
            task: Mutex::new(Some(task)),
        }
    }

    /// Status for every configured connection, including account and menu failures.
    pub async fn status(&self) -> Result<Vec<ChannelStatus>, KernelError> {
        let current = lock(&self.current).clone();
        let mut statuses = Vec::new();
        for (name, slot) in current {
            let (key, state) = match slot.current {
                Current::Running(channel) => {
                    statuses.push(channel.status().await?);
                    continue;
                }
                Current::Opening(opening) => (
                    None,
                    ChannelState::Opening {
                        retrying: lock(&opening.retrying).clone(),
                    },
                ),
                Current::Stopped(failure) => (None, ChannelState::Stopped { failure }),
                Current::Duplicate { key, owner } => (Some(key), ChannelState::Duplicate { owner }),
                Current::AwaitingSecret(secret) => (None, ChannelState::AwaitingSecret { secret }),
            };
            statuses.push(ChannelStatus {
                name,
                key,
                state,
                menu_failure: None,
                recent_failures: Vec::new(),
            });
        }
        Ok(statuses)
    }

    /// Signal stop and wait until every connection and its helpers have stopped.
    pub async fn shutdown(&self) -> Result<(), ChannelError> {
        self.stop.cancel();
        let task = lock(&self.task).take();
        if let Some(task) = task {
            task.await.map_err(ChannelError::Unjoined)??;
        }
        Ok(())
    }
}
impl Drop for ChannelSupervisor {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

/// The supervisor task's state: the slots it shares for status, and the identifications it runs.
struct Supervision {
    kernel: Arc<Kernel>,
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    build: crate::status::HostBuild,
    link: Arc<dyn Link>,
    current: Arc<Mutex<BTreeMap<String, Slot>>>,
    stop: CancellationToken,
    openings: JoinSet<Opened>,
}

impl Supervision {
    /// Reconcile with each view and each set of open secrets, and admit identified accounts,
    /// until stopped or either source ends.
    ///
    /// Each reconciliation reads the latest of both, so a view and a set published together
    /// end in one state, whichever arrives first.
    async fn run(
        &mut self,
        mut views: watch::Receiver<Arc<View>>,
        mut secrets: watch::Receiver<Arc<OpenSecrets>>,
    ) -> Result<(), ChannelError> {
        // A node keeps its name, so it is read once.
        let node = self.store.node().await.map_err(KernelError::from)?.name;
        loop {
            let view = views.borrow_and_update().clone();
            let open = secrets.borrow_and_update().clone();
            self.reconcile(&view, &open, &node).await?;
            loop {
                tokio::select! {
                    biased;
                    () = self.stop.cancelled() => return Ok(()),
                    changed = views.changed() => match changed {
                        Ok(()) => break,
                        Err(_) => return Ok(()),
                    },
                    changed = secrets.changed() => match changed {
                        Ok(()) => break,
                        Err(_) => return Ok(()),
                    },
                    Some(opened) = self.openings.join_next() => {
                        self.admit(opened.map_err(ChannelError::Unjoined)?);
                    }
                }
            }
        }
    }

    /// Replace each slot whose settings, route or secrets changed, and start the accounts that
    /// have none; the others are untouched.
    async fn reconcile(
        &mut self,
        view: &View,
        open: &OpenSecrets,
        node: &NodeName,
    ) -> Result<(), ChannelError> {
        let mut settings = settings::read(&view.config.document)
            .map_err(|error| ChannelError::Config(error.to_string()))?;
        // An account another node holds has no slot here, and so no status either.
        settings.retain(|_, setting| setting.held_by(node));
        let routes: BTreeMap<_, _> = settings
            .iter()
            .map(|(name, setting)| {
                (
                    name.clone(),
                    view.exports
                        .channel(&setting.plugin)
                        .map(|export| export.code)
                        .map_err(|error| error.message),
                )
            })
            .collect();
        let old = lock(&self.current).clone();
        for (name, slot) in old {
            let unchanged = settings.get(&name).is_some_and(|settings| {
                *settings == slot.settings && resolved(settings, open) == slot.secrets
            }) && routes.get(&name) == Some(&slot.route);
            if !unchanged {
                stop_slot(&slot).await?;
                lock(&self.current).remove(&name);
            }
        }
        {
            let mut current = lock(&self.current);
            let owned: BTreeSet<_> = current
                .values()
                .filter_map(|slot| match &slot.current {
                    Current::Running(channel) => Some(channel.key.clone()),
                    _ => None,
                })
                .collect();
            // A duplicate whose owner is gone opens again.
            current.retain(|_, slot| {
                !matches!(&slot.current, Current::Duplicate { key, .. } if !owned.contains(key))
            });
        }
        for (name, settings) in settings {
            if self.stop.is_cancelled() {
                break;
            }
            if lock(&self.current).contains_key(&name) {
                continue;
            }
            let route = routes[&name].clone();
            let secrets = resolved(&settings, open);
            let awaited = secrets
                .iter()
                .find_map(|(secret, version)| version.is_none().then(|| secret.clone()));
            let current = match (view.exports.channel(&settings.plugin), awaited) {
                (Err(error), _) => Current::Stopped(Some(ChannelFailure::from(
                    &ChannelError::Config(error.message),
                ))),
                (Ok(_), Some(secret)) => Current::AwaitingSecret(secret),
                (Ok(export), None) => Current::Opening(Opening::start(
                    &mut self.openings,
                    name.clone(),
                    self.kernel.clone(),
                    self.store.clone(),
                    settings.transport(),
                    export,
                    self.stop.child_token(),
                )),
            };
            lock(&self.current).insert(
                name,
                Slot {
                    settings,
                    route,
                    secrets,
                    current,
                },
            );
        }
        Ok(())
    }

    /// Start an identified account unless another connection owns it; an opening its slot no
    /// longer holds was replaced, and its account is dropped.
    fn admit(&mut self, (name, opening, result): Opened) {
        let settings = match lock(&self.current).get(&name) {
            Some(Slot {
                settings,
                current: Current::Opening(active),
                ..
            }) if Arc::ptr_eq(active, &opening) => settings.clone(),
            _ => return,
        };
        let next = match result {
            Ok(Some(adapter)) => {
                let key = adapter.identity().key();
                match self.owner(&key) {
                    Some(owner) => Current::Duplicate { key, owner },
                    None => Current::Running(Arc::new(Channel::start(
                        self.kernel.clone(),
                        adapter,
                        settings,
                        opening.code,
                        self.clock.clone(),
                        self.build.clone(),
                        self.link.clone(),
                    ))),
                }
            }
            Ok(None) => Current::Stopped(None),
            Err(error) => Current::Stopped(Some(ChannelFailure::from(&error))),
        };
        if let Some(slot) = lock(&self.current).get_mut(&name) {
            slot.current = next;
        }
    }

    /// The running connection that owns `key`.
    fn owner(&self, key: &str) -> Option<String> {
        lock(&self.current)
            .iter()
            .find_map(|(name, slot)| match &slot.current {
                Current::Running(channel) if channel.key == key => Some(name.clone()),
                _ => None,
            })
    }

    /// Stop every connection, then wait for every identification to end.
    async fn shutdown(&mut self) -> Result<(), ChannelError> {
        let snapshot = lock(&self.current).clone();
        let mut failure = None;
        for (name, slot) in snapshot {
            if let Err(error) = stop_slot(&slot).await {
                failure.get_or_insert(error);
            }
            if let Some(slot) = lock(&self.current).get_mut(&name) {
                slot.current = Current::Stopped(None);
            }
        }
        while let Some(opened) = self.openings.join_next().await {
            if let Err(error) = opened {
                failure.get_or_insert(ChannelError::Unjoined(error));
            }
        }
        failure.map_or(Ok(()), Err)
    }
}

/// Stop a slot's connection and wait for it; an identification only reads, so it is signalled
/// and its end drained with the others.
async fn stop_slot(slot: &Slot) -> Result<(), ChannelError> {
    match &slot.current {
        Current::Opening(opening) => opening.stop(),
        Current::Running(channel) => {
            if let Err(error) = channel.shutdown().await {
                if matches!(error, ChannelError::Unjoined(_)) {
                    return Err(error);
                }
                tracing::error!(%error, "previous channel owner stopped with an error");
            }
        }
        Current::Stopped(_) | Current::Duplicate { .. } | Current::AwaitingSecret(_) => {}
    }
    Ok(())
}
