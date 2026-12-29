//! Connections follow registered settings, usable mapper generations and the secrets they read.
//!
//! Each account that may be on this node has a task of its own, which finds out which account it is
//! and serves it whenever it is this node's turn. The supervisor starts the tasks, replaces one
//! when what it was started from changes, and lets go of the accounts that the control plane has
//! this node hold and no task serves.
use super::{
    account::{AccountTask, Claims, Shown},
    *,
};
use enco_kernel::{Export, OpenSecrets, SecretVersion, Secrets, View};
use std::{collections::BTreeSet, time::Duration};
use tokio::{task::JoinSet, time::Instant};

/// How long this node goes on holding an account that no connection of it serves.
///
/// The account may be one that no longer lists this node, or that does not open here.
const UNSERVED_MAX: Duration = Duration::from_mins(2);

/// How often the supervisor looks for such accounts.
const LOOK_EVERY: Duration = Duration::from_secs(10);

/// One configured account, and what it was started from; a change in any of them replaces it.
#[derive(Clone)]
struct Slot {
    settings: ConnectionSettings,
    route: Result<CodeRef, String>,
    secrets: ReadSecrets,
    current: Current,
}

/// What each secret an account reads resolves to here; none for one that is not open.
type ReadSecrets = BTreeMap<SecretName, Option<SecretVersion>>;

#[derive(Clone)]
enum Current {
    /// It is not served here, for the reason its state gives.
    Idle(ChannelState),
    /// Its task is under way, or has ended and shows why.
    Task(Arc<AccountTask>),
}

/// What each secret `settings` reads resolves to in `open`.
fn resolved(settings: &ConnectionSettings, open: &OpenSecrets) -> ReadSecrets {
    settings
        .secrets
        .values()
        .map(|secret| (secret.clone(), open.get(secret).map(|open| open.version)))
        .collect()
}

/// The code `settings` name in `view`; when there is none, why.
fn route(
    settings: &ConnectionSettings,
    view: &View,
) -> Result<Export<dyn enco_kernel::Channel>, String> {
    let export = view.exports.channel(&settings.plugin);
    export.map_err(|error| error.message)
}

/// Each configured account, by its connection's name in the `channel` table.
type Slots = Arc<Mutex<BTreeMap<String, Slot>>>;

/// Maintains the configured connections, and waits until one has stopped before it replaces it.
pub struct ChannelSupervisor {
    deps: ChannelDeps,
    slots: Slots,
    stop: CancellationToken,
    task: Mutex<Option<JoinHandle<Result<(), ChannelError>>>>,
}

impl ChannelSupervisor {
    /// Follow the registry's active view and this node's open secrets, opening accounts through
    /// their fixed mapper code.
    ///
    /// From then on the other nodes may ask this one to let go of an account.
    pub fn start(deps: ChannelDeps, secrets: &dyn Secrets) -> Self {
        let views = deps.kernel.registry().subscribe();
        let secrets = secrets.subscribe();
        let slots = Slots::default();
        let stop = CancellationToken::new();
        let mut supervision = Supervision {
            deps: deps.clone(),
            claims: Claims::default(),
            slots: slots.clone(),
            stop: stop.clone(),
            releases: JoinSet::new(),
            unserved: BTreeMap::new(),
        };
        let task = tokio::spawn(async move {
            let result = supervision.run(views, secrets).await;
            let stopped = supervision.shutdown().await;
            result.and(stopped)
        });
        Self {
            deps,
            slots,
            stop,
            task: Mutex::new(Some(task)),
        }
    }

    /// Status for every configured connection, including account and menu failures.
    pub async fn status(&self) -> Result<Vec<ChannelStatus>, KernelError> {
        let slots = lock(&self.slots).clone();
        let mut statuses = Vec::new();
        for (name, slot) in slots {
            let (state, account) = match slot.current {
                Current::Idle(state) => (state, None),
                Current::Task(task) => match task.shown() {
                    Shown::State(state, account) => (state, account),
                    Shown::Running(channel) => {
                        statuses.push(channel.status().await?);
                        continue;
                    }
                },
            };
            let recent_failures = match &account {
                Some(account) => self.deps.recent_failures(account).await?,
                None => Vec::new(),
            };
            statuses.push(ChannelStatus {
                name,
                account,
                state,
                menu_failure: None,
                recent_failures,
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

/// The supervisor task's state.
struct Supervision {
    deps: ChannelDeps,
    claims: Claims,
    /// Shared for the status.
    slots: Slots,
    stop: CancellationToken,
    /// The accounts being let go of.
    releases: JoinSet<()>,
    /// The holds of this node that no connection serves, each with since when.
    unserved: BTreeMap<(ChannelAccount, Epoch), Instant>,
}

impl Supervision {
    /// Reconcile with each view and each set of open secrets, and pass on what other nodes ask,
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
        let node = self.deps.store.member().name.clone();
        let mut requests = self.deps.store.release_requests();
        let mut look = tokio::time::interval(LOOK_EVERY);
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
                    Some((account, asker)) = requests.next() => self.pass_on(&account, asker),
                    _ = look.tick() => self.release_unserved(),
                    Some(_) = self.releases.join_next() => {}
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
        let settings = settings::read(&view.config.document)
            .map_err(|error| ChannelError::Config(error.to_string()))?;
        let old = lock(&self.slots).clone();
        for (name, slot) in old {
            let configured = settings.get(&name);
            let unchanged = configured.is_some_and(|settings| {
                *settings == slot.settings
                    && resolved(settings, open) == slot.secrets
                    && route(settings, view).map(|export| export.code) == slot.route
            });
            if unchanged {
                continue;
            }
            if let Current::Task(task) = &slot.current {
                let held = self.hold_of(&name);
                task.finish().await?;
                // One that is not to be here any more is let go of at once. Otherwise the next
                // connection takes it anew.
                let is_listed = configured.is_some_and(|settings| settings.nodes.contains(node));
                if !is_listed && let Some((account, epoch)) = held {
                    self.release(account, epoch);
                }
            }
            lock(&self.slots).remove(&name);
        }
        for (name, settings) in settings {
            if self.stop.is_cancelled() {
                break;
            }
            if lock(&self.slots).contains_key(&name) {
                continue;
            }
            let export = route(&settings, view);
            let secrets = resolved(&settings, open);
            let slot = Slot {
                route: export
                    .as_ref()
                    .map(|export| export.code)
                    .map_err(Clone::clone),
                current: self.begin(node, &settings, export, &secrets),
                secrets,
                settings,
            };
            lock(&self.slots).insert(name, slot);
        }
        Ok(())
    }

    /// Start the task of the account of `settings` with the code of `export`, unless it is not for
    /// `node`, which is this one, or it cannot be opened here now.
    fn begin(
        &self,
        node: &NodeName,
        settings: &ConnectionSettings,
        export: Result<Export<dyn enco_kernel::Channel>, String>,
        secrets: &ReadSecrets,
    ) -> Current {
        if !settings.nodes.contains(node) {
            return Current::Idle(ChannelState::Elsewhere {
                nodes: settings.nodes.clone(),
            });
        }
        let export = match export {
            Ok(export) => export,
            Err(reason) => {
                let failure = ChannelFailure::from(&ChannelError::Config(reason));
                return Current::Idle(ChannelState::Stopped {
                    failure: Some(failure),
                });
            }
        };
        let awaited = secrets.iter().find(|(_, version)| version.is_none());
        if let Some((secret, _)) = awaited {
            return Current::Idle(ChannelState::AwaitingSecret {
                secret: secret.clone(),
            });
        }
        let task = AccountTask::start(
            self.deps.clone(),
            self.claims.clone(),
            settings.clone(),
            export,
            &self.stop,
        );
        Current::Task(Arc::new(task))
    }

    /// The account that the connection `name` serves, with the hold it does so in; none when it
    /// serves none now.
    fn hold_of(&self, name: &str) -> Option<(ChannelAccount, Epoch)> {
        let claims = self.claims.borrow();
        let mut claims = claims.iter();
        let (account, claim) = claims.find(|(_, claim)| claim.by == name)?;
        Some((account.clone(), claim.serving.as_ref()?.epoch))
    }

    /// Tell the connection that serves `account` that the node `asker` asks this one to let go of
    /// it.
    ///
    /// What no connection serves is let go of after a while in any case. A connection that has yet
    /// to see to another node hears of this one when it asks again.
    fn pass_on(&self, account: &ChannelAccount, asker: NodeId) {
        let claims = self.claims.borrow();
        let serving = claims.get(account).and_then(|claim| claim.serving.as_ref());
        if let Some(serving) = serving {
            let _ = serving.askers.try_send(asker);
        }
    }

    /// Let go of each account that the control plane has this node hold, and that no connection has
    /// served for a while.
    fn release_unserved(&mut self) {
        let mut held: BTreeSet<_> = self.deps.store.accounts_held_here().into_iter().collect();
        for (account, claim) in self.claims.borrow().iter() {
            if let Some(serving) = &claim.serving {
                held.remove(&(account.clone(), serving.epoch));
            }
        }
        let now = Instant::now();
        self.unserved.retain(|hold, _| held.contains(hold));
        for hold in held {
            let since = *self.unserved.entry(hold.clone()).or_insert(now);
            if now.duration_since(since) >= UNSERVED_MAX {
                // Should that fail, it is looked at again after as long.
                self.unserved.insert(hold.clone(), now);
                let (account, epoch) = hold;
                self.release(account, epoch);
            }
        }
    }

    fn release(&mut self, account: ChannelAccount, epoch: Epoch) {
        let (store, stop) = (self.deps.store.clone(), self.stop.clone());
        self.releases.spawn(async move {
            let released = store.release_account(&account, epoch);
            if let Some(Err(error)) = stop.run_until_cancelled(released).await {
                tracing::error!(%error, %account, "a channel account was not let go of");
            }
        });
    }

    /// Stop every connection, then wait for what is being let go of.
    async fn shutdown(&mut self) -> Result<(), ChannelError> {
        self.stop.cancel();
        let slots = lock(&self.slots).clone();
        let mut failure = None;
        for (name, slot) in slots {
            if let Current::Task(task) = &slot.current
                && let Err(error) = task.ended().await
            {
                failure.get_or_insert(error);
            }
            if let Some(slot) = lock(&self.slots).get_mut(&name) {
                slot.current = Current::Idle(ChannelState::Stopped { failure: None });
            }
        }
        while self.releases.join_next().await.is_some() {}
        failure.map_or(Ok(()), Err)
    }
}
