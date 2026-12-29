//! Holding channel accounts: whose turn it is, taking one and letting go of it, and what the
//! connection of one that this node holds goes by meanwhile.
use super::{
    FullNodeStore, KnownNodes, SpaceStore, StoreError, connections, consensus::AccountRecords,
    contact::Attendances, control, exchange::ASK_AGAIN_PAUSE, own_lease::Confirmed,
};
use crate::link::is_connected;
use async_trait::async_trait;
use enco_core::{AbsenceId, Binding, ChannelAccount, CommitPos, Epoch, NodeId, NodeName, Nodes};
use enco_kernel::{ChannelHold, NotSent, SubmitError};
use enco_space::{
    AccountRecord, Attendance, CommandBody, ReleaseAccountRejection, Released,
    TakeAccountRejection, Term, Turn, gives_way, turn,
};
use std::{sync::Arc, time::Duration};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

/// How long the connection waits for another node to have what it accepted before it asks whether
/// this node is the one that is out of contact.
const COPY_WAIT: Duration = Duration::from_secs(5);

/// How long the copy of a node that asks for an account may take to be complete. The account goes
/// on being served meanwhile.
const ASKER_COPY_WAIT: Duration = Duration::from_secs(30);

/// A channel account that this node took, and holds until it lets go of it or another node takes
/// it over.
///
/// The node serves an account only in a hold it began since it started, so whatever it had on its
/// way before does nothing.
#[derive(Clone)]
pub struct HeldAccount {
    space: Arc<SpaceStore>,
    account: ChannelAccount,
    epoch: Epoch,
}

impl HeldAccount {
    /// The account that this node took.
    pub fn account(&self) -> &ChannelAccount {
        &self.account
    }

    /// Which hold of the account this is.
    pub fn epoch(&self) -> Epoch {
        self.epoch
    }

    /// What the connection of the account asks before each request, until `stop` is cancelled.
    pub(crate) fn for_connection(self, stop: CancellationToken) -> Arc<dyn ChannelHold> {
        Arc::new(ConnectionHold { held: self, stop })
    }

    /// Resolve once this node does not hold the account any more, by what it has applied.
    pub(crate) async fn ended(&self) {
        let mut accounts = self.space.published.accounts();
        let has_ended = |accounts: &AccountRecords| !self.is_held(accounts);
        // The sender is the store's own.
        let _ = accounts.wait_for(has_ended).await;
    }

    /// Whether this node still holds the account, by `accounts`.
    fn is_held(&self, accounts: &AccountRecords) -> bool {
        let own = Binding {
            node: self.space.member.node,
            epoch: self.epoch,
        };
        let record = accounts.get(&self.account);
        record.and_then(AccountRecord::binding) == Some(own)
    }

    /// How much longer this node may speak for the account, unless it is confirmed again; none when
    /// it may not now.
    fn remains(&self) -> Option<Duration> {
        let nodes = self.space.applied_nodes();
        let absent = nodes.absent.get(&self.space.member.node).copied();
        self.space.lease.remains(absent, Term::of_channels())
    }
}

/// The hold of an account as the account's connection goes by it.
struct ConnectionHold {
    held: HeldAccount,
    /// Cancelled once the connection is to stop, so that it does not wait for contact.
    stop: CancellationToken,
}

#[async_trait]
impl ChannelHold for ConnectionHold {
    async fn may_send(&self) -> Result<(), NotSent> {
        let space = &self.held.space;
        let mut changes = AccountChanges::of(space);
        loop {
            // Seen before they are asked, so nothing that changes after that is missed.
            changes.mark_unchanged();
            if !self.held.is_held(&space.published.accounts().borrow()) {
                return Err(NotSent);
            }
            if self.held.remains().is_some() {
                return Ok(());
            }
            // A machine that was asleep is in contact again at once.
            space.lease.ask_soon();
            tokio::select! {
                biased;
                () = self.stop.cancelled() => return Err(NotSent),
                () = changes.next() => {}
            }
        }
    }

    async fn suspended(&self) {
        let mut changes = AccountChanges::of(&self.held.space);
        loop {
            changes.mark_unchanged();
            let Some(remains) = self.held.remains() else {
                return;
            };
            tokio::select! {
                () = tokio::time::sleep(remains) => {}
                () = changes.next() => {}
            }
        }
    }
}

/// Wakes whoever goes by who holds an account and which nodes are in contact, once either may have
/// changed.
///
/// That time alone passes is not told: a node that is away may be gone by then.
pub(crate) struct AccountChanges {
    accounts: watch::Receiver<AccountRecords>,
    nodes: watch::Receiver<Arc<KnownNodes>>,
    attendances: watch::Receiver<Attendances>,
    confirmed: watch::Receiver<Confirmed>,
}

impl AccountChanges {
    fn of(space: &SpaceStore) -> Self {
        Self {
            accounts: space.published.accounts(),
            nodes: space.published.applied_nodes(),
            attendances: space.in_contact.attendances.clone(),
            confirmed: space.lease.confirmed(),
        }
    }

    /// Take all that changed so far as seen.
    pub(crate) fn mark_unchanged(&mut self) {
        self.accounts.mark_unchanged();
        self.nodes.mark_unchanged();
        self.attendances.mark_unchanged();
        self.confirmed.mark_unchanged();
    }

    /// Resolve once something changed that is not taken as seen.
    pub(crate) async fn next(&mut self) {
        // The senders are the store's own.
        tokio::select! {
            _ = self.accounts.changed() => {}
            _ = self.nodes.changed() => {}
            _ = self.attendances.changed() => {}
            _ = self.confirmed.changed() => {}
        }
    }
}

impl FullNodeStore {
    /// Who holds each channel account that a node ever held, by what this node has applied.
    fn accounts(&self) -> watch::Receiver<AccountRecords> {
        self.space.published.accounts()
    }

    /// What wakes whoever waits for this node's turn to serve an account.
    pub(crate) fn account_changes(&self) -> AccountChanges {
        AccountChanges::of(&self.space)
    }

    /// The accounts this node holds, each with the hold it is in.
    pub(crate) fn accounts_held_here(&self) -> Vec<(ChannelAccount, Epoch)> {
        let accounts = self.accounts().borrow().clone();
        let here = accounts.values().filter_map(|record| {
            let binding = record.binding()?;
            let is_here = binding.node == self.member().node;
            is_here.then(|| (record.account.clone(), binding.epoch))
        });
        here.collect()
    }

    /// The node that holds `account`, as far as this node has applied; none while none does.
    pub(crate) fn account_holder(&self, account: &ChannelAccount) -> Option<NodeName> {
        let holder = self.accounts().borrow().get(account)?.holder()?;
        let nodes = self.space.applied_nodes();
        let mut known = nodes.members.iter().chain(&nodes.removed);
        Some(known.find(|member| member.node == holder)?.name.clone())
    }

    /// Why this node's copy of the connection of `account` takes nothing more; none while it does.
    pub(crate) fn connection_stopped(&self, account: &ChannelAccount) -> Option<String> {
        let hold = self.accounts().borrow().get(account)?.hold.epoch;
        self.copies.connection_stopped(account, hold)
    }

    /// Those that `named` names and that are full nodes of the Space, in the same order.
    fn listed(&self, named: &Nodes) -> Vec<NodeId> {
        let nodes = self.space.applied_nodes();
        let listed = named.iter().filter_map(|name| {
            let mut full = nodes.full_nodes();
            Some(full.find(|full| full.name == name)?.node)
        });
        listed.collect()
    }

    /// How each node stands with regard to the channel accounts it may serve, as of this moment.
    fn attendance(&self) -> impl Fn(NodeId) -> Attendance + use<> {
        let attendances = self.space.in_contact.attendances.borrow().clone();
        let now = self.space.lease.now();
        move |node| attendances.of(node, now)
    }

    /// What this node does now to come to hold `account`, for which the owner `named` the nodes;
    /// with `others_first` it lets every other go before it.
    ///
    /// It waits while it was not confirmed lately, for what it reads may be out of date.
    pub(crate) fn turn(&self, account: &ChannelAccount, named: &Nodes, others_first: bool) -> Turn {
        if !self.space.lease.is_confirmed_lately() {
            return Turn::Wait;
        }
        let accounts = self.accounts().borrow().clone();
        let record = accounts.get(account);
        let node = self.member().node;
        let listed = self.listed(named);
        turn(node, &listed, record, self.attendance(), others_first)
    }

    /// Whether this node lets go of an account it holds for `member`, which asks for it, when the
    /// owner `named` the nodes for it.
    pub(crate) fn gives_way(&self, member: NodeId, named: &Nodes) -> bool {
        let node = self.member().node;
        gives_way(node, member, &self.listed(named), self.attendance())
    }

    /// Bring this node's copy of the connection of `account` as far as it can be, before the node
    /// takes the account; whether that is far enough.
    ///
    /// It is not while it may still get what a node that let go of the account did last. A copy
    /// that has stopped gets no further. One may also go further than where that node ended, which
    /// had less when it took the account and then did nothing with it.
    pub(crate) async fn prepare_account(
        &self,
        account: &ChannelAccount,
    ) -> Result<bool, StoreError> {
        self.copies.gather_connection(account).await?;
        let accounts = self.accounts().borrow().clone();
        let Some(&AccountRecord {
            hold,
            released: Some(Released { end }),
            ..
        }) = accounts.get(account)
        else {
            return Ok(true);
        };
        if self.connection_end(account).await? >= end || self.connection_stopped(account).is_some()
        {
            return Ok(true);
        }
        let attendance = self.attendance();
        Ok(matches!(
            attendance(hold.node),
            Attendance::Away { gone: true, .. }
        ))
    }

    /// Have the control plane give `account` to this node, where `turn` said it may take it; none
    /// when another node has it by then.
    ///
    /// The connection goes on from the state this node has of it.
    pub async fn take_account(
        &self,
        account: &ChannelAccount,
        absence: Option<AbsenceId>,
    ) -> Result<Option<HeldAccount>, SubmitError> {
        let after = self
            .accounts()
            .borrow()
            .get(account)
            .map(|record| record.hold.epoch);
        let body = CommandBody::TakeAccount {
            account: account.clone(),
            after,
            node: self.member().node,
            absence,
        };
        let taken = self.space.decide(body, control::take_account_decision);
        let epoch = match taken.await? {
            Ok(epoch) => epoch,
            // A node that is no full node any more learns by itself that it was removed.
            Err(
                TakeAccountRejection::AnotherHold
                | TakeAccountRejection::HeldElsewhere
                | TakeAccountRejection::NotFullNode,
            ) => return Ok(None),
        };
        Ok(Some(HeldAccount {
            space: Arc::clone(&self.space),
            account: account.clone(),
            epoch,
        }))
    }

    /// Have the control plane record that this node let go of `account`, which it held in `held`
    /// and serves no more in that hold.
    ///
    /// While the control plane is out of reach it is asked again after each pause. Another node may
    /// take the account over meanwhile, which comes to the same.
    pub(crate) async fn release_account(
        &self,
        account: &ChannelAccount,
        held: Epoch,
    ) -> Result<(), StoreError> {
        let end = self.connection_end(account).await?;
        loop {
            let body = CommandBody::ReleaseAccount {
                account: account.clone(),
                held,
                end,
            };
            let released = self.space.decide(body, control::release_account_decision);
            match released.await {
                // Either way the hold has ended.
                Ok(Ok(()) | Err(ReleaseAccountRejection::NotHeld)) => return Ok(()),
                Err(SubmitError::Store(error)) => return Err(error),
                Err(SubmitError::Control(error)) => {
                    tracing::debug!(%error, %account, "that this node let go was not recorded yet");
                    tokio::time::sleep(ASK_AGAIN_PAUSE).await;
                }
            }
        }
    }

    /// Wait until the copy that `member` has of the connection of `account`, which this node holds,
    /// is as far as this one is now; whether it came to that in time.
    pub(crate) async fn until_copied_by(
        &self,
        member: NodeId,
        account: &ChannelAccount,
    ) -> Result<bool, StoreError> {
        let end = self.connection_end(account).await?;
        let telling = &self.sessions.telling;
        let copied = telling.until_connection_copied(account, end, |copy| copy == member);
        Ok(tokio::time::timeout(ASKER_COPY_WAIT, copied).await.is_ok())
    }

    /// Wait until the service may let go of what the connection of `account` has accepted by now.
    ///
    /// That is once another full node has it as well. When none does for a while, or this node is
    /// connected with none, it is once the control plane has confirmed this node after it accepted
    /// that. For a node that is out of contact itself takes longer to know so, and what the service
    /// let go of meanwhile would be with this node alone when another takes the account over.
    pub(crate) async fn until_kept(&self, account: &ChannelAccount) -> Result<(), StoreError> {
        let accepted = self.space.lease.now();
        let end = self.connection_end(account).await?;
        let links = self.space.links();
        let nodes = self.space.applied_nodes();
        let mut others = nodes.full_nodes();
        let connected = others.any(|full| is_connected(&links, full.node));
        let confirmed = async {
            if connected {
                tokio::time::sleep(COPY_WAIT).await;
            }
            self.space.lease.until_confirmed_since(accepted).await;
        };
        tokio::select! {
            () = self.sessions.telling.until_connection_copied(account, end, |_| true) => {}
            () = confirmed => {}
        }
        Ok(())
    }

    /// The last commit to the connection of `account` this node has; none before the first.
    async fn connection_end(
        &self,
        account: &ChannelAccount,
    ) -> Result<Option<CommitPos>, StoreError> {
        let account = account.clone();
        let last = move |connection: &_| connections::last(connection, &account);
        self.database.read(last).await
    }
}
