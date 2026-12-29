//! This node's lease: whether it goes on with what it holds.
//!
//! The control plane confirms a node every few seconds. What the node holds stays with it for a
//! while after the last time, and it writes nothing to a tree once that has run out: whoever takes
//! the tree over counts on it. Every write asks the clock itself, for a timer stands still while
//! the machine sleeps.
use super::{
    SpaceStore, StoreError,
    control::{self, absences, members},
    database,
};
use crate::clock::SteadyClock;
use chrono::SubsecRound;
use enco_core::{AbsenceId, DateTime, NodeId, Utc};
use enco_kernel::LostContact;
use enco_space::{Lease, Moment, Term};
use rusqlite::Connection;
use std::{sync::Arc, time::Duration};
use tokio::sync::{Notify, watch};

/// How long ago a confirmation may be for this node to go by what it read of the control plane.
///
/// A node is confirmed every five seconds, so this is more than twice as long: one time that is
/// missed says nothing.
const LATELY: Duration = Duration::from_secs(12);

/// When the control plane last confirmed this node, as its tasks share it.
pub(in crate::store) struct OwnLease {
    clock: Arc<dyn SteadyClock>,
    started: Moment,
    confirmed: watch::Sender<Confirmed>,
    /// Told when someone waits for the node to be confirmed.
    wanted: Notify,
}

/// When this node asked the control plane for the confirmation it got last.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::store) struct Confirmed {
    lease: Lease,
    /// The same moment by the wall clock, for whoever reads since when contact is lost; that of the
    /// start while the node has not been confirmed since.
    at: DateTime<Utc>,
}

impl OwnLease {
    /// That of a node that just started, whose time goes by `clock`.
    pub(in crate::store) fn new(clock: Arc<dyn SteadyClock>) -> Self {
        let confirmed = Confirmed {
            lease: Lease::default(),
            at: Utc::now().trunc_subsecs(3),
        };
        Self {
            started: clock.now(),
            clock,
            confirmed: watch::Sender::new(confirmed),
            wanted: Notify::new(),
        }
    }

    /// The moment it is by the clock that leases are counted by.
    pub(in crate::store) fn now(&self) -> Moment {
        self.clock.now()
    }

    /// The control plane confirmed what this node asked at `asked`, which the wall clock had as
    /// `at`.
    pub(in crate::store) fn confirm(&self, asked: Moment, at: DateTime<Utc>) {
        self.confirmed.send_modify(|confirmed| {
            confirmed.lease.renew(asked);
            confirmed.at = at.trunc_subsecs(3);
        });
    }

    /// Whether the control plane confirmed this node within the last `span`, or the node started
    /// within it.
    pub(in crate::store) fn is_confirmed_within(&self, span: Duration) -> bool {
        let renewed = self.confirmed.borrow().lease.renewed();
        self.now() < renewed.unwrap_or(self.started).plus(span)
    }

    /// Whether the control plane confirmed this node lately, so what it has read is how things
    /// stand.
    ///
    /// Otherwise more may have been decided since, and the node that led may lead without a
    /// majority.
    pub(in crate::store) fn is_confirmed_lately(&self) -> bool {
        self.is_confirmed_within(LATELY)
    }

    /// The last confirmation; whoever follows it is woken by the next.
    pub(in crate::store) fn confirmed(&self) -> watch::Receiver<Confirmed> {
        self.confirmed.subscribe()
    }

    /// Resolve once someone waits for the node to be confirmed, who need not wait for the next time
    /// it asks by itself.
    pub(in crate::store) async fn wanted(&self) {
        self.wanted.notified().await;
    }

    /// Have the node ask to be confirmed now, and not only the next time it does by itself.
    pub(in crate::store) fn ask_soon(&self) {
        self.wanted.notify_one();
    }

    /// Wait until the control plane has confirmed what this node asked at `since` or later.
    pub(in crate::store) async fn until_confirmed_since(&self, since: Moment) {
        let mut confirmed = self.confirmed();
        let renewed = |confirmed: &Confirmed| confirmed.lease.renewed() >= Some(since);
        while !renewed(&confirmed.borrow_and_update()) {
            self.ask_soon();
            // The sender is this lease's own.
            let _ = confirmed.changed().await;
        }
    }

    /// How much longer this node goes on with what stays with it for `term`, unless it is confirmed
    /// again; none when it does not now.
    ///
    /// It goes by what it reads of itself: that it is `absent`, or is not.
    pub(in crate::store) fn remains(
        &self,
        absent: Option<AbsenceId>,
        term: Term,
    ) -> Option<Duration> {
        let runs_out = self.confirmed.borrow().lease.runs_out(absent, term)?;
        let remains = runs_out.0.checked_sub(self.now().0)?;
        (!remains.is_zero()).then_some(remains)
    }

    /// Whether `node`, whose database this is, goes on with the trees it holds now.
    pub(in crate::store) fn goes_on(
        &self,
        connection: &Connection,
        node: NodeId,
    ) -> Result<bool, StoreError> {
        let Some(term) = term_of_trees(connection, node)? else {
            return Ok(false);
        };
        let absent = absences::of(connection, node)?;
        let lease = self.confirmed.borrow().lease;
        Ok(lease.lasts(absent, term, self.now()))
    }

    /// How `node`, whose database this is, is out of contact, counted from when it was last
    /// confirmed.
    pub(in crate::store) fn lost_contact(
        &self,
        connection: &Connection,
        node: NodeId,
    ) -> Result<LostContact, StoreError> {
        let Confirmed { lease, at: since } = *self.confirmed.borrow();
        // One that has not been confirmed since it started goes on with nothing.
        let term = lease.renewed().and(term_of_trees(connection, node)?);
        Ok(LostContact {
            since,
            until: since + term.map_or(Duration::ZERO, |term| term.goes_on),
            trees_wait: !self.goes_on(connection, node)?,
        })
    }
}

/// How long the trees that `node` holds stay with it while it is out of contact; none for a
/// witness, which holds none.
///
/// While no decision on the uptime it declared last has reached it, that is the shorter of the two:
/// the others may go by either.
pub(in crate::store) fn term_of_trees(
    connection: &Connection,
    node: NodeId,
) -> Result<Option<Term>, StoreError> {
    let Some(uptime) = members::uptime(connection, node)? else {
        return Ok(None);
    };
    let term = Term::of_trees(uptime);
    Ok(Some(match database::declared_uptime(connection)? {
        Some(declared) if !control::is_decided(connection, declared.command)? => {
            term.shorter(Term::of_trees(declared.uptime))
        }
        _ => term,
    }))
}

impl SpaceStore {
    /// Wait until this node goes on with the trees it holds, which it does unless it is out of
    /// contact for too long.
    ///
    /// A machine that was asleep asks to be confirmed as soon as someone waits here.
    pub(in crate::store) async fn until_in_contact(&self) -> Result<(), StoreError> {
        let mut applied = self.published.applied();
        let mut confirmed = self.lease.confirmed();
        loop {
            // Seen before it is asked, so neither a confirmation nor the end of an absence after
            // that is missed.
            confirmed.mark_unchanged();
            applied.mark_unchanged();
            let (lease, node) = (Arc::clone(&self.lease), self.member.node);
            let goes_on = move |connection: &Connection| lease.goes_on(connection, node);
            if self.database.read(goes_on).await? {
                return Ok(());
            }
            self.lease.ask_soon();
            // Both senders are this store's own.
            tokio::select! {
                _ = confirmed.changed() => {}
                _ = applied.changed() => {}
            }
        }
    }
}

#[cfg(test)]
impl OwnLease {
    /// The lease of a node that the control plane confirmed just now.
    pub(in crate::store) fn just_confirmed() -> Self {
        let lease = Self::new(crate::clock::RuntimeClock::start());
        lease.confirm(lease.now(), Utc::now());
        lease
    }
}
