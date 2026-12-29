//! Which nodes of the Space are in contact, as this node tells its kernel and its status.
//!
//! Of itself it goes by its lease. Of the others it goes by the absences the control plane
//! recorded, each counted on this node's own clock from when the node read of it. Time passes
//! without anything changing in the store, and a timer stands still while the machine sleeps, so
//! the clock is asked every second. Whoever serves channel accounts counts by the same moments, and
//! asks the clock itself.
use super::{StoreError, control::members, database::Database, own_lease::OwnLease};
use crate::{following::Following, sqlite::Ordered};
use chrono::SubsecRound;
use enco_core::{AbsenceId, DateTime, NodeId, NodeRef, Uptime, Utc};
use enco_kernel::{AbsentKind, AbsentNode, Contact, ContactHere};
use enco_space::{Absences, Attendance, MemberRecord, MemberState, Moment, Term};
use std::{collections::BTreeMap, sync::Arc, time::Duration};
use tokio::sync::watch;

/// How often the clock is asked.
const LOOK_EVERY: Duration = Duration::from_secs(1);

/// How long this node goes without being confirmed before it says that it is out of contact.
const LOST_AFTER: Duration = Duration::from_secs(30);

/// How long a node is in contact again, without a break, before it counts as back.
///
/// A laptop wakes for some seconds now and then while it is closed, and a bad connection comes and
/// goes.
const STEADY_AFTER: Duration = Duration::from_mins(5);

/// When this node read that others are away or back, by its own clock.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(in crate::store) struct Attendances {
    /// The absences that have not ended, each with when this node read of it.
    absences: Absences,
    /// The nodes that were away before and are there, each with when this node read that.
    there_since: BTreeMap<NodeId, Moment>,
}

impl Attendances {
    /// How `node` stands at `now` with regard to the channel accounts it may serve.
    pub(in crate::store) fn of(&self, node: NodeId, now: Moment) -> Attendance {
        let Some(absence) = self.absences.of(node) else {
            let since = self.there_since.get(&node);
            let steady = since.is_none_or(|since| is_steady(*since, now));
            return Attendance::There { steady };
        };
        let runs_out = self.absences.runs_out(absence, Term::of_channels());
        Attendance::Away {
            absence,
            gone: runs_out.is_some_and(|runs_out| runs_out <= now),
        }
    }
}

/// What this node knows of who is in contact, for whoever follows it.
#[derive(Clone)]
pub(in crate::store) struct InContact {
    /// As it is now, for the kernel and the status.
    pub(in crate::store) contact: watch::Receiver<Contact>,
    /// The moments that it follows from.
    pub(in crate::store) attendances: watch::Receiver<Attendances>,
}

/// Tell who is in contact in the Space of `node`, whose store `database` is, until shutdown.
///
/// It is told anew whenever the node `applied` something or was confirmed by its `lease`, and as
/// time passes.
pub(super) fn start(
    node: NodeId,
    database: Ordered<Database>,
    applied: watch::Receiver<Option<u64>>,
    lease: Arc<OwnLease>,
) -> (InContact, Following) {
    let (sender, contact) = watch::channel(Contact::default());
    let (attendances, told_attendances) = watch::channel(Attendances::default());
    let watching = Watching {
        node,
        database,
        steady_from: lease.now(),
        lease,
        records: Vec::new(),
        attendances,
        read_at: BTreeMap::new(),
    };
    let following = Following::start(|stop| async move {
        stop.run_until_cancelled(watching.run(applied, sender))
            .await;
    });
    let in_contact = InContact {
        contact,
        attendances: told_attendances,
    };
    (in_contact, following)
}

/// What this node goes by as it watches who is in contact.
struct Watching {
    node: NodeId,
    database: Ordered<Database>,
    lease: Arc<OwnLease>,
    /// From when this node counts as steady; later and later for as long as it is out of contact.
    steady_from: Moment,
    /// The record of every node that is or was a member.
    records: Vec<MemberRecord>,
    attendances: watch::Sender<Attendances>,
    /// When this node read of each absence that has not ended, by the wall clock.
    read_at: BTreeMap<AbsenceId, DateTime<Utc>>,
}

impl Watching {
    async fn run(
        mut self,
        mut applied: watch::Receiver<Option<u64>>,
        sender: watch::Sender<Contact>,
    ) {
        let mut confirmed = self.lease.confirmed();
        let mut read = true;
        loop {
            match self.look(read).await {
                Ok(now) => {
                    sender.send_if_modified(|contact| {
                        let changed = *contact != now;
                        *contact = now;
                        changed
                    });
                }
                Err(error) => tracing::error!(%error, "who is in contact was not read"),
            }
            // The senders are the store's own, and it keeps them for longer than this.
            read = tokio::select! {
                _ = applied.changed() => true,
                _ = confirmed.changed() => false,
                () = tokio::time::sleep(LOOK_EVERY) => false,
            };
        }
    }

    /// Who is in contact now; with `read` the nodes' records are read anew first.
    async fn look(&mut self, read: bool) -> Result<Contact, StoreError> {
        if read {
            self.read().await?;
        }
        let here = self.here().await?;
        // What was read of the others may be long out of date.
        if !self.lease.is_confirmed_lately() {
            return Ok(Contact {
                here,
                ..Contact::default()
            });
        }
        let (absent, back) = self.others();
        Ok(Contact { here, absent, back })
    }

    /// Read the nodes' records, and learn from them who is absent since when.
    async fn read(&mut self) -> Result<(), StoreError> {
        self.records = self.database.read(members::read).await?;
        let (now, at) = (self.lease.now(), Utc::now().trunc_subsecs(3));
        let open: Vec<_> = self
            .records
            .iter()
            .filter_map(MemberRecord::absent)
            .collect();
        let there = self.records.iter().filter(|record| {
            let last = record.absences.last();
            last.is_some_and(|absence| absence.back_at.is_some())
        });
        let there = there.map(|record| record.member.node);
        self.read_at = first_seen(&self.read_at, open.iter().copied(), at);
        self.attendances.send_if_modified(|attendances| {
            let before = attendances.clone();
            attendances.there_since = first_seen(&before.there_since, there, now);
            attendances.absences.learn(open, now);
            *attendances != before
        });
        Ok(())
    }

    /// Whether this node is in contact now.
    async fn here(&mut self) -> Result<ContactHere, StoreError> {
        let now = self.lease.now();
        if self.lease.is_confirmed_within(LOST_AFTER) {
            return Ok(if now < self.steady_from {
                ContactHere::Regained
            } else {
                ContactHere::Steady
            });
        }
        self.steady_from = now.plus(STEADY_AFTER);
        let (lease, node) = (Arc::clone(&self.lease), self.node);
        let lost = move |connection: &_| lease.lost_contact(connection, node);
        Ok(ContactHere::Lost(self.database.read(lost).await?))
    }

    /// The other nodes that are away now, and those that were and are back.
    fn others(&self) -> (Vec<AbsentNode>, Vec<NodeRef>) {
        let now = self.lease.now();
        let attendances = self.attendances.borrow();
        let others = || {
            let records = self.records.iter();
            records.filter(|record| record.member.node != self.node)
        };
        let absent = others().filter_map(|record| {
            let absence = record.absent()?;
            let term = term(record);
            Some(AbsentNode {
                node: node_ref(record),
                absence,
                since: record.absence(absence)?.since,
                until: *self.read_at.get(&absence)? + term.waited,
                gone: attendances.absences.runs_out(absence, term)? <= now,
                kind: absent_kind(record),
            })
        });
        let back = others().filter(|record| {
            let since = attendances.there_since.get(&record.member.node);
            since.is_some_and(|since| is_steady(*since, now))
        });
        (absent.collect(), back.map(node_ref).collect())
    }
}

/// Whether a node that is there again since `since` counts as back at `now`.
fn is_steady(since: Moment, now: Moment) -> bool {
    since.plus(STEADY_AFTER) <= now
}

/// When each of `keys` was first seen: as `known` has it, and `now` for one that is new.
fn first_seen<K: Ord, T: Copy>(
    known: &BTreeMap<K, T>,
    keys: impl Iterator<Item = K>,
    now: T,
) -> BTreeMap<K, T> {
    keys.map(|key| {
        let seen = known.get(&key).copied().unwrap_or(now);
        (key, seen)
    })
    .collect()
}

/// How long what the node of `record` holds stays with it. A witness, which holds nothing, is meant
/// to be there all the time.
fn term(record: &MemberRecord) -> Term {
    let uptime = record.member.as_full().map(|full| full.uptime);
    Term::of_trees(uptime.unwrap_or(Uptime::AlwaysOn))
}

fn node_ref(record: &MemberRecord) -> NodeRef {
    NodeRef {
        id: record.member.node,
        name: record.member.name.clone(),
    }
}

/// What the Space expects of the node of `record` when it is away.
fn absent_kind(record: &MemberRecord) -> AbsentKind {
    match (&record.state, record.member.as_full()) {
        (MemberState::Removed(_), _) => AbsentKind::Removed,
        (_, None) => AbsentKind::Witness,
        (_, Some(full)) => match full.uptime {
            Uptime::AlwaysOn => AbsentKind::AlwaysOn,
            Uptime::OftenOffline => AbsentKind::OftenOffline,
        },
    }
}
