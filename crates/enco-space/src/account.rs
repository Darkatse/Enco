//! Which node holds a channel account, and whose turn it is to take it.
//!
//! The owner names the nodes an account may be on, in the order of preference. The node that holds
//! the account does not pick the next one: it only lets go. Whichever node may serve the account
//! judges by itself whether it is its turn, and only a node itself knows whether it can. So an
//! account that no one holds yet, a node that is away or back or starts again, and a list that
//! changed all come to the same few steps.
use enco_core::{AbsenceId, Binding, ChannelAccount, CommitPos, NodeId};
use std::time::Duration;

/// How long a node lets each node that is there and comes before it go first.
///
/// One that can serve the account takes it well within that.
const EACH_BEFORE: Duration = Duration::from_secs(10);

/// Who holds a channel account, as the control plane records it: its latest hold alone, for no one
/// asks of an earlier one.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AccountRecord {
    /// The account that is held.
    pub account: ChannelAccount,
    /// Its latest hold.
    pub hold: Binding,
    /// How the node let go of it; none while it holds it.
    pub released: Option<Released>,
}

/// How the hold of a channel account ended, as the node that let go of it said.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Released {
    /// The last commit to the account; none when there never was one. A node whose copy goes as far
    /// has all there is.
    pub end: Option<CommitPos>,
}

impl AccountRecord {
    /// Who holds the account now; none once the last to hold it let go of it.
    pub fn binding(&self) -> Option<Binding> {
        self.released.is_none().then_some(self.hold)
    }

    /// The node that holds the account now, as [`Self::binding`] says.
    pub fn holder(&self) -> Option<NodeId> {
        self.binding().map(|binding| binding.node)
    }
}

/// How a node stands with the rest of its Space, as the one that asks has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Attendance {
    /// It is in contact with the others.
    There {
        /// Whether it has been for a while, so that it is not likely to be away again at once.
        steady: bool,
    },
    /// The control plane recorded that the others do not hear from it.
    Away {
        /// Which of its absences this is.
        absence: AbsenceId,
        /// Whether it is for so long that it serves no account any more.
        gone: bool,
    },
}

/// What a node that may serve a channel account does to come to hold it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Turn {
    /// It takes the account, unless another has by then.
    Take {
        /// How long it lets the others go first, from when it found that no one serves the account.
        after: Duration,
        /// The absence it goes by, when the node that holds the account is gone.
        absence: Option<AbsenceId>,
    },
    /// It asks this node, which holds the account, to let go of it.
    Ask(NodeId),
    /// It waits. The node that holds the account is there and is to keep it, or may still serve it.
    Wait,
}

/// What `node`, one of the nodes `listed` for an account in the owner's order, does to come to hold
/// it as `record` stands, by how each node stands to `attendance`.
///
/// An account that the node holds by the record is one it held before it started again. It takes
/// that one anew, so whatever it had on its way then comes to nothing.
///
/// With `others_first` it goes after every other, wherever it is listed, and asks none to let go.
/// The others do not know of that, and those after it still let it go first: so it waits through
/// the whole list, its own place included.
pub fn turn(
    node: NodeId,
    listed: &[NodeId],
    record: Option<&AccountRecord>,
    attendance: impl Fn(NodeId) -> Attendance,
    others_first: bool,
) -> Turn {
    let is_there = |other: &&NodeId| matches!(attendance(**other), Attendance::There { .. });
    let before = listed
        .iter()
        .take_while(|other| others_first || **other != node);
    let take = |absence| Turn::Take {
        after: before.clone().filter(is_there).map(|_| EACH_BEFORE).sum(),
        absence,
    };
    let Some(holder) = record.and_then(AccountRecord::holder) else {
        return take(None);
    };
    if holder == node {
        return Turn::Take {
            after: Duration::ZERO,
            absence: None,
        };
    }
    match attendance(holder) {
        Attendance::Away {
            absence,
            gone: true,
        } => take(Some(absence)),
        Attendance::Away { gone: false, .. } => Turn::Wait,
        Attendance::There { .. }
            if !others_first && gives_way(holder, node, listed, attendance) =>
        {
            Turn::Ask(holder)
        }
        Attendance::There { .. } => Turn::Wait,
    }
}

/// Whether `holder`, which holds an account, lets go of it for `node`, which can serve it, by the
/// nodes `listed` for it in the owner's order.
///
/// It does when the other comes first and has been there for a while. Both go by this: the one that
/// asks, and the one that is asked, by the list it serves the account under.
pub fn gives_way(
    holder: NodeId,
    node: NodeId,
    listed: &[NodeId],
    attendance: impl Fn(NodeId) -> Attendance,
) -> bool {
    let either = |listed: &&NodeId| **listed == node || **listed == holder;
    let comes_first = listed.iter().find(either) == Some(&node);
    comes_first && attendance(node) == Attendance::There { steady: true }
}

#[cfg(test)]
mod tests {
    use super::*;
    use enco_core::Epoch;

    const STEADY: Attendance = Attendance::There { steady: true };

    struct Scene {
        nodes: [NodeId; 3],
        attendance: [Attendance; 3],
        record: Option<AccountRecord>,
    }

    impl Scene {
        fn new() -> Self {
            Self {
                nodes: [1, 2, 3].map(|node| format!("{node:026}").parse().unwrap()),
                attendance: [STEADY; 3],
                record: None,
            }
        }

        fn held_by(mut self, index: usize) -> Self {
            self.record = Some(AccountRecord {
                account: ChannelAccount::new("telegram", "42"),
                hold: Binding {
                    node: self.nodes[index],
                    epoch: Epoch(3),
                },
                released: None,
            });
            self
        }

        fn away(mut self, index: usize, gone: bool) -> Self {
            let absence = self.absence(index);
            self.attendance[index] = Attendance::Away { absence, gone };
            self
        }

        fn absence(&self, index: usize) -> AbsenceId {
            AbsenceId {
                node: self.nodes[index],
                number: 1,
            }
        }

        fn stands(&self, node: NodeId) -> Attendance {
            let index = self.nodes.iter().position(|known| *known == node);
            self.attendance[index.unwrap()]
        }

        /// What the node `index` does when the nodes `listed` are named for the account.
        fn turn(&self, index: usize, listed: &[usize]) -> Turn {
            self.turn_by(index, listed, false)
        }

        /// The same, by whether the node lets the others go first.
        fn turn_by(&self, index: usize, listed: &[usize], others_first: bool) -> Turn {
            let listed: Vec<_> = listed.iter().map(|index| self.nodes[*index]).collect();
            let (node, record) = (self.nodes[index], self.record.as_ref());
            let stands = |node| self.stands(node);
            turn(node, &listed, record, stands, others_first)
        }
    }

    fn take(before: u32, absence: Option<AbsenceId>) -> Turn {
        Turn::Take {
            after: EACH_BEFORE * before,
            absence,
        }
    }

    #[test]
    fn an_account_that_no_one_holds_goes_to_the_first_that_is_there_and_takes_it() {
        let all = [0, 1, 2];
        let scene = Scene::new();
        assert_eq!(
            all.map(|node| scene.turn(node, &all)),
            [0, 1, 2].map(|before| take(before, None))
        );
        // One that is away is not waited for, however short a time it has been.
        let scene = Scene::new().away(0, false);
        assert_eq!(
            [1, 2].map(|node| scene.turn(node, &all)),
            [0, 1].map(|before| take(before, None))
        );

        let mut released = Scene::new().held_by(0);
        released.record.as_mut().unwrap().released = Some(Released { end: None });
        assert_eq!(released.turn(1, &[1, 0]), take(0, None));
    }

    #[test]
    fn an_account_is_taken_from_a_node_only_once_that_is_gone() {
        let all = [0, 1, 2];
        let there = Scene::new().held_by(0);
        assert_eq!(there.turn(1, &all), Turn::Wait);
        let away = Scene::new().held_by(0).away(0, false);
        assert_eq!(away.turn(1, &all), Turn::Wait);
        let gone = Scene::new().held_by(0).away(0, true);
        let absence = Some(gone.absence(0));
        assert_eq!(
            [1, 2].map(|node| gone.turn(node, &all)),
            [0, 1].map(|before| take(before, absence))
        );
        // The same when the list no longer names the node that held it.
        assert_eq!(gone.turn(2, &[2]), take(0, absence));
    }

    #[test]
    fn a_node_asks_only_one_that_comes_after_it_and_only_once_it_is_steady() {
        let held_by_second = Scene::new().held_by(1);
        let second = held_by_second.nodes[1];
        assert_eq!(held_by_second.turn(0, &[0, 1, 2]), Turn::Ask(second));
        assert_eq!(held_by_second.turn(2, &[0, 1, 2]), Turn::Wait);
        assert_eq!(held_by_second.turn(2, &[0, 2]), Turn::Ask(second));

        let mut just_back = Scene::new().held_by(1);
        just_back.attendance[0] = Attendance::There { steady: false };
        assert_eq!(just_back.turn(0, &[0, 1, 2]), Turn::Wait);
    }

    /// The others still let it go first, so it takes the account only after the last of them would.
    #[test]
    fn a_node_that_lets_the_others_go_first_takes_an_account_after_all_of_them() {
        let all = [0, 1, 2];
        let scene = Scene::new();
        assert_eq!(
            [1, 2].map(|node| scene.turn(node, &all)),
            [take(1, None), take(2, None)]
        );
        assert_eq!(scene.turn_by(0, &all, true), take(3, None));
        // It asks no one to let go, and waits for none that is away.
        let held = Scene::new().held_by(1);
        assert_eq!(held.turn_by(0, &all, true), Turn::Wait);
        let gone = Scene::new().held_by(1).away(1, true);
        let absence = Some(gone.absence(1));
        assert_eq!(gone.turn_by(0, &all, true), take(2, absence));
    }

    /// It starts again in a hold of its own, and lets no other go first: they see that it holds the
    /// account, and wait.
    #[test]
    fn a_node_takes_what_it_held_before_anew_at_once() {
        let scene = Scene::new().held_by(2);
        assert_eq!(scene.turn(2, &[0, 1, 2]), take(0, None));
    }
}
