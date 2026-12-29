//! How long a node goes on with what it holds while it hears nothing of the control plane, and when
//! another may go on in its place.
//!
//! No node can tell from outside whether another has stopped or is only out of contact. So each
//! promises beforehand: unless the control plane confirms it, it stops by itself. The others wait
//! until that promise has run out, however the node fares.
//!
//! A node is confirmed once it has read every decision made before it asked, and it counts from
//! when it asked. While it reads that it is absent it does nothing, however long ago it was
//! confirmed. So as long as it goes on, its absence was recorded after it asked, and whoever waits
//! counts from when it saw that record, which is later still. Each counts on its own clock, and no
//! two clocks are compared: they only have to run about equally fast, and the others wait a little
//! longer for what they differ.
use enco_core::{AbsenceId, NodeId, Uptime};
use std::{collections::BTreeMap, time::Duration};

/// A moment by the clock of one node, which goes on while the machine sleeps, as the time since
/// some moment of its own.
///
/// It means nothing to another node, nor after that machine starts again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Moment(pub Duration);

impl Moment {
    /// The moment `after` this one.
    pub fn plus(self, after: Duration) -> Self {
        Self(self.0.saturating_add(after))
    }
}

/// How long what a node holds stays with it once it is out of contact.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Term {
    /// How long the node goes on after it asked for the confirmation it got last.
    pub goes_on: Duration,
    /// How long the others wait after they learned that it is absent.
    ///
    /// It is longer, by more than two clocks drift apart meanwhile.
    pub waited: Duration,
}

impl Term {
    /// The one of the two in which the node goes on for less long.
    pub fn shorter(self, other: Self) -> Self {
        if other.goes_on < self.goes_on {
            other
        } else {
            self
        }
    }

    /// How long the trees a full node holds stay with it, by whether its machine is there all the
    /// time.
    ///
    /// One that is gets the time to be brought back, by its own Agent if need be. One that is not
    /// was most likely closed, and its work is to go on soon.
    pub const fn of_trees(uptime: Uptime) -> Self {
        match uptime {
            Uptime::AlwaysOn => Self {
                goes_on: Duration::from_mins(15),
                waited: Duration::from_secs(15 * 60 + 15),
            },
            Uptime::OftenOffline => Self::SHORT,
        }
    }

    /// How long the channel accounts a full node holds stay with it, whichever node it is.
    ///
    /// No one knows whether the owner writes while no node reads, so they are not left waiting. It
    /// is longer than the control plane takes to have another node order its commands, so a node
    /// that is there keeps its accounts meanwhile.
    pub const fn of_channels() -> Self {
        Self::SHORT
    }

    /// For what is to go on soon.
    const SHORT: Self = Self {
        goes_on: Duration::from_secs(28),
        waited: Duration::from_secs(30),
    };
}

/// How long ago the control plane confirmed a node, which goes on with what it holds for as long as
/// that is recent.
///
/// A node that starts has no confirmation, for it does not know how long it was gone.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Lease {
    /// When it asked for the confirmation it got last.
    renewed: Option<Moment>,
}

impl Lease {
    /// The control plane confirmed what the node asked at `asked`: the node has read every decision
    /// made before.
    pub fn renew(&mut self, asked: Moment) {
        self.renewed = self.renewed.max(Some(asked));
    }

    /// When it asked for the confirmation it got last; none since it started.
    pub fn renewed(&self) -> Option<Moment> {
        self.renewed
    }

    /// Until when the node goes on with what stays with it for `term`, unless it is confirmed
    /// again; none when it goes on with nothing.
    ///
    /// That is so while it reads that it is `absent`: the others count from that record, whatever
    /// it declared since of how long it is there.
    pub fn runs_out(&self, absent: Option<AbsenceId>, term: Term) -> Option<Moment> {
        let renewed = self.renewed.filter(|_| absent.is_none())?;
        Some(renewed.plus(term.goes_on))
    }

    /// Whether the node still goes on at `now` with what stays with it for `term`, as
    /// [`Self::runs_out`] says.
    pub fn lasts(&self, absent: Option<AbsenceId>, term: Term, now: Moment) -> bool {
        let until = self.runs_out(absent, term);
        until.is_some_and(|until| now < until)
    }
}

/// The absences that have not ended, each with when a node learned of it.
///
/// A node that starts again has forgotten when, and learns of each anew.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct Absences {
    learned: BTreeMap<AbsenceId, Moment>,
}

impl Absences {
    /// Learn at `now` that exactly `open` have not ended.
    pub fn learn(&mut self, open: impl IntoIterator<Item = AbsenceId>, now: Moment) {
        let learned = |absence| (absence, *self.learned.get(&absence).unwrap_or(&now));
        self.learned = open.into_iter().map(learned).collect();
    }

    /// The absence `node` is in; none when it is in none, as far as this node knows.
    pub fn of(&self, node: NodeId) -> Option<AbsenceId> {
        let mut open = self.learned.keys();
        open.find(|absence| absence.node == node).copied()
    }

    /// When what an absent node holds for `term` is no longer its own; none when `absence` has
    /// ended, as far as this node knows.
    pub fn runs_out(&self, absence: AbsenceId, term: Term) -> Option<Moment> {
        let learned = self.learned.get(&absence)?;
        Some(learned.plus(term.waited))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two clocks that are out of step by one part in a thousand, more than any machine's are, do
    /// not make up for what the others wait longer.
    #[test]
    fn the_others_wait_longer_than_two_clocks_drift_apart() {
        let of_trees = [Uptime::AlwaysOn, Uptime::OftenOffline].map(Term::of_trees);
        for Term { goes_on, waited } in of_trees.into_iter().chain([Term::of_channels()]) {
            assert!(waited - goes_on > waited / 500, "{waited:?}");
        }
    }
}
