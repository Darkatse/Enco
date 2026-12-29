//! One configured account on one of the nodes listed for it: finding out which account it is,
//! waiting for this node's turn, serving it, and letting go of it.
//!
//! Each step is this node's own to judge, and only it knows whether it can serve the account. So a
//! node asks the service for itself right before it takes the account, and the nodes ask nothing of
//! one another but to let go.
use super::*;
use crate::limits::CHANNEL_OTHERS_FIRST;
use enco_kernel::{ChannelBackoff, ChannelSettings, Export};
use enco_space::Turn;
use std::{collections::btree_map, time::Duration};
use tokio::{sync::mpsc, time::Instant};

/// For how long it counts that the service said which account this is.
const IDENTIFIED_LATELY: Duration = Duration::from_secs(30);

/// How long this node waits before it tries the same again to come to hold the account.
const TRY_AGAIN: Duration = Duration::from_secs(10);

/// How often a node that waits for its turn looks again at how long the others have been away.
const LOOK_EVERY: Duration = Duration::from_secs(1);

/// Which accounts this node serves or waits to serve, each with the connection that does; no two
/// connections of a node do so for one account.
pub(super) type Claims = watch::Sender<BTreeMap<ChannelAccount, Claim>>;

/// A connection's claim to an account on this node.
pub(super) struct Claim {
    /// The connection's name in the `channel` table.
    pub(super) by: String,
    /// How it serves the account; none while it waits.
    pub(super) serving: Option<Serving>,
}

/// How a connection serves an account.
pub(super) struct Serving {
    /// The hold in which it does.
    pub(super) epoch: Epoch,
    /// Takes the next node that asks this one to let go of the account.
    pub(super) askers: mpsc::Sender<NodeId>,
}

/// What is to be shown of an account.
#[derive(Clone)]
pub(super) enum Shown {
    /// Its state, with the account once the service said which it is.
    State(ChannelState, Option<ChannelAccount>),
    /// Its connection says.
    Running(Arc<Channel>),
}

/// The task that serves one configured account, as its supervisor has it.
pub(super) struct AccountTask {
    shown: Arc<Mutex<Shown>>,
    /// Also cancelled with the supervisor's `stop`.
    finish: CancellationToken,
    task: tokio::sync::Mutex<Option<JoinHandle<Result<(), ChannelError>>>>,
}

impl AccountTask {
    /// Serve the account of `settings` through the mapper `export` whenever it is this node's turn,
    /// until `stop` is cancelled or until a failure that needs the owner.
    pub(super) fn start(
        deps: ChannelDeps,
        claims: Claims,
        settings: ConnectionSettings,
        export: Export<dyn enco_kernel::Channel>,
        stop: &CancellationToken,
    ) -> Self {
        let opening = ChannelState::Opening { retrying: None };
        let shown = Arc::new(Mutex::new(Shown::State(opening, None)));
        let finish = stop.child_token();
        let account = Account {
            transport: settings.transport(),
            deps,
            claims,
            settings,
            export,
            shown: shown.clone(),
            stop: stop.clone(),
            finish: finish.clone(),
            free_since: None,
            unanswered: None,
        };
        Self {
            shown,
            finish,
            task: tokio::sync::Mutex::new(Some(tokio::spawn(account.run()))),
        }
    }

    /// What is to be shown of the account now.
    pub(super) fn shown(&self) -> Shown {
        lock(&self.shown).clone()
    }

    /// Have the connection stop once it has sent the reply it is sending, and wait until it has:
    /// whoever serves the account next does so at once.
    ///
    /// The control plane still has this node hold the account, if it did.
    pub(super) async fn finish(&self) -> Result<(), ChannelError> {
        self.finish.cancel();
        self.ended().await
    }

    /// Wait until the connection and its helpers have stopped.
    pub(super) async fn ended(&self) -> Result<(), ChannelError> {
        match self.task.lock().await.take() {
            Some(task) => task.await.map_err(ChannelError::Unjoined)?,
            None => Ok(()),
        }
    }
}

struct Account {
    deps: ChannelDeps,
    claims: Claims,
    settings: ConnectionSettings,
    transport: ChannelSettings,
    export: Export<dyn enco_kernel::Channel>,
    shown: Arc<Mutex<Shown>>,
    /// Stops the connection at once.
    stop: CancellationToken,
    /// Cancelled with `stop`, or by itself when the connection may first finish what it is sending.
    finish: CancellationToken,
    /// Since when this node may take the account, as far as it knows; none while it may not.
    free_since: Option<Instant>,
    /// What the service failed with when this node last served the account, and when it gave up.
    ///
    /// None when that ended in another way, or when the service did not say either which account it
    /// is and does again.
    unanswered: Option<(ChannelFailure, Instant)>,
}

/// What to do about the account next.
enum Next {
    /// Ask the service anew which account it is, for that may have changed or it may not answer.
    Identify,
    /// Nothing: this was stopped, or failed in a way that needs the owner.
    End,
}

impl Account {
    async fn run(mut self) -> Result<(), ChannelError> {
        while let Some(identified) = self.identify().await {
            let identified_at = Instant::now();
            let account = identified.identity().channel_account();
            let Some(claimed) = self.claim(account).await else {
                break;
            };
            let served = self.serve_in_turn(&claimed, identified, identified_at);
            if let Next::End = served.await? {
                break;
            }
        }
        Ok(())
    }

    fn show(&self, state: ChannelState, account: Option<&ChannelAccount>) {
        *lock(&self.shown) = Shown::State(state, account.cloned());
    }

    /// Ask the service which account this is, again and again while it does not answer; none once
    /// stopped, or when it fails in a way that needs the owner.
    async fn identify(&mut self) -> Option<Arc<dyn IdentifiedChannel>> {
        let mut backoff = ChannelBackoff::default();
        self.show(ChannelState::Opening { retrying: None }, None);
        loop {
            let identified = self.finish.run_until_cancelled(self.identify_once());
            let error = match identified.await? {
                Ok(identified) => return Some(identified),
                Err(error) => error,
            };
            let failure = Some(ChannelFailure::from(&error));
            let Some(fault) = error.retryable_fault() else {
                self.show(ChannelState::Stopped { failure }, None);
                return None;
            };
            let pause = tokio::time::sleep(backoff.next(fault.retry_after));
            // Not only reading fails, so once the service answers this, it may be read as well.
            self.unanswered = None;
            self.show(ChannelState::Opening { retrying: failure }, None);
            self.finish.run_until_cancelled(pause).await?;
        }
    }

    async fn identify_once(&self) -> Result<Arc<dyn IdentifiedChannel>, ChannelError> {
        let (code, store) = (self.export.code, self.deps.store.clone());
        let identified = self.export.adapter.identify(&self.transport, code, store);
        health::call(&self.deps.kernel, &code, identified).await
    }

    /// Wait until no other connection of this node is for `account`; none once stopped.
    async fn claim(&self, account: ChannelAccount) -> Option<Claimed> {
        let mut changes = self.claims.subscribe();
        loop {
            changes.mark_unchanged();
            let mut other = None;
            self.claims
                .send_if_modified(|claims| match claims.entry(account.clone()) {
                    btree_map::Entry::Occupied(claim) => {
                        other = Some(claim.get().by.clone());
                        false
                    }
                    btree_map::Entry::Vacant(free) => {
                        free.insert(Claim {
                            by: self.settings.name.clone(),
                            serving: None,
                        });
                        true
                    }
                });
            let Some(other) = other else {
                return Some(Claimed {
                    claims: self.claims.clone(),
                    account,
                });
            };
            self.show(ChannelState::Duplicate { served_by: other }, Some(&account));
            // This task keeps a sender.
            let _ = self.finish.run_until_cancelled(changes.changed()).await?;
        }
    }

    /// Wait for this node's turn to serve the account `claimed`, which the service said at
    /// `identified_at` is the `identified` one, and serve it.
    async fn serve_in_turn(
        &mut self,
        claimed: &Claimed,
        identified: Arc<dyn IdentifiedChannel>,
        identified_at: Instant,
    ) -> Result<Next, ChannelError> {
        let account = &claimed.account;
        let store = self.deps.store.clone();
        let mut changes = store.account_changes();
        // What it did last without coming to hold the account, and when it may do the same again.
        let mut tried = None;
        loop {
            // Seen before the turn is read, so nothing that changes after that is missed.
            changes.mark_unchanged();
            let others_first = self.others_first().is_some();
            let turn = store.turn(account, &self.settings.nodes, others_first);
            self.show(self.standby(account), Some(account));
            let due = self.due(turn).map(|due| match tried {
                Some((last, again)) if last == turn => due.max(again),
                _ => due,
            });
            let its_turn = async {
                match due {
                    Some(due) => tokio::time::sleep_until(due).await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                biased;
                () = self.finish.cancelled() => return Ok(Next::End),
                () = its_turn => {}
                () = changes.next() => continue,
                () = tokio::time::sleep(LOOK_EVERY) => continue,
            }
            if identified_at.elapsed() > IDENTIFIED_LATELY {
                return Ok(Next::Identify);
            }
            tried = Some((turn, Instant::now() + TRY_AGAIN));
            let held = self.come_to_hold(account, turn);
            match self.finish.run_until_cancelled(held).await {
                None => return Ok(Next::End),
                Some(Some(held)) => return self.serve(claimed, held, identified).await,
                Some(None) => {}
            }
        }
    }

    /// When this node does what its `turn` is, at the soonest; none while that is to wait.
    fn due(&mut self, turn: Turn) -> Option<Instant> {
        let now = Instant::now();
        match turn {
            Turn::Take { after, .. } => Some(*self.free_since.get_or_insert(now) + after),
            Turn::Ask(_) => {
                self.free_since = None;
                Some(now)
            }
            Turn::Wait => {
                self.free_since = None;
                None
            }
        }
    }

    /// Do what this node's `turn` is; the hold it took, if it came to that.
    async fn come_to_hold(&self, account: &ChannelAccount, turn: Turn) -> Option<HeldAccount> {
        let store = &self.deps.store;
        let absence = match turn {
            Turn::Take { absence, .. } => absence,
            Turn::Ask(holder) => {
                store.ask_to_release(holder, account).await;
                return None;
            }
            Turn::Wait => return None,
        };
        let taken = async {
            // It goes on from what the last holder left, as far as there is a way to have it.
            if !store.prepare_account(account).await? {
                return Ok(None);
            }
            store.take_account(account, absence).await
        };
        taken
            .await
            .unwrap_or_else(|error: enco_kernel::SubmitError| {
                tracing::warn!(%error, %account, "a channel account was not taken");
                None
            })
    }

    /// Why this node lets the others go first for now, if it does: what the service failed with.
    fn others_first(&self) -> Option<&ChannelFailure> {
        let (failure, gave_up) = self.unanswered.as_ref()?;
        (gave_up.elapsed() < CHANNEL_OTHERS_FIRST).then_some(failure)
    }

    fn standby(&self, account: &ChannelAccount) -> ChannelState {
        let store = &self.deps.store;
        ChannelState::Standby {
            holder: store.account_holder(account),
            others_first: self.others_first().cloned(),
            copy_stopped: store.connection_stopped(account),
        }
    }

    /// Serve the account `claimed` in the hold `held` until that ends, this node cannot any more,
    /// or another that comes before it asks for the account.
    async fn serve(
        &mut self,
        claimed: &Claimed,
        held: HeldAccount,
        identified: Arc<dyn IdentifiedChannel>,
    ) -> Result<Next, ChannelError> {
        self.free_since = None;
        self.unanswered = None;
        let (account, epoch) = (&claimed.account, held.epoch());
        let (askers, mut asked) = mpsc::channel(1);
        claimed.serves(Serving { epoch, askers });
        let channel = Arc::new(Channel::start(
            self.deps.clone(),
            identified,
            held.clone(),
            self.settings.clone(),
            self.export.code,
            &self.stop,
        ));
        *lock(&self.shown) = Shown::Running(channel.clone());
        let ended = tokio::select! {
            () = held.ended() => Ended::NotHeld,
            ended = channel.ended() => ended,
            () = self.finish.cancelled() => channel.finish().await,
            () = self.until_asked(account, &mut asked) => channel.finish().await,
        };
        settled(channel.shutdown().await)?;
        let next = match ended {
            _ if self.finish.is_cancelled() => return Ok(Next::End),
            Ended::NotHeld => return Ok(Next::Identify),
            Ended::Finished => Next::Identify,
            Ended::Unanswered(failure) => {
                self.unanswered = Some((failure, Instant::now()));
                Next::Identify
            }
            // Its state says why, and stays shown.
            Ended::Failed => Next::End,
        };
        let released = self.deps.store.release_account(account, epoch);
        let Some(released) = self.finish.run_until_cancelled(released).await else {
            return Ok(Next::End);
        };
        released?;
        Ok(next)
    }

    /// Wait until one of the nodes that `asked` for `account` comes before this one for it, and has
    /// a copy of the connection that is as far as this one's.
    async fn until_asked(&self, account: &ChannelAccount, asked: &mut mpsc::Receiver<NodeId>) {
        let store = &self.deps.store;
        while let Some(asker) = asked.recv().await {
            if !store.gives_way(asker, &self.settings.nodes) {
                continue;
            }
            match store.until_copied_by(asker, account).await {
                Ok(true) => return,
                Ok(false) => {}
                Err(error) => tracing::error!(%error, %account, "an account was not let go of"),
            }
        }
        // The claim keeps the sender for as long as the account is served.
        std::future::pending().await
    }
}

/// What came of stopping a connection: it fails only when the connection may still be running.
fn settled(stopped: Result<(), ChannelError>) -> Result<(), ChannelError> {
    match stopped {
        Err(error @ ChannelError::Unjoined(_)) => Err(error),
        Err(error) => {
            tracing::error!(%error, "a channel connection stopped with an error");
            Ok(())
        }
        Ok(()) => Ok(()),
    }
}

/// A connection's claim to an account, which ends when this is dropped.
struct Claimed {
    claims: Claims,
    account: ChannelAccount,
}

impl Claimed {
    /// Note that the connection is `serving` the account from now on.
    fn serves(&self, serving: Serving) {
        self.claims.send_modify(|claims| {
            if let Some(claim) = claims.get_mut(&self.account) {
                claim.serving = Some(serving);
            }
        });
    }
}

impl Drop for Claimed {
    fn drop(&mut self) {
        self.claims
            .send_modify(|claims| drop(claims.remove(&self.account)));
    }
}
