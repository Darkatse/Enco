//! What is checked of the model: the promises that hold in every reachable state, and what some
//! state shows, so that they are not kept vacuously.
use super::*;

/// What holds in every reachable state.
pub(super) const ALWAYS: [(&str, Predicate); 10] = [
    ("at most one node goes on with the tree", one_goes_on),
    ("its holder alone writes a hold", written_by_holder),
    ("two copies are alike up to where both came", one_line),
    ("a copy is never stuck", never_stuck),
    ("an input is taken once", taken_once),
    ("an accepted input waits or was taken", nothing_lost),
    ("an input goes back to what is there", goes_back_within),
    ("what was done stands, or is told once", told_once),
    ("a halt of the tree reaches every Session", halted_whole),
    ("only a change that was accepted is recorded", as_decided),
];

/// The node whose copy of the tree goes furthest, by the latest hold first.
fn furthest(world: &World) -> &Node {
    let nodes = world.nodes.iter();
    nodes.max_by_key(|node| node.end()).unwrap()
}

/// The line of the tree.
fn line(world: &World) -> &[Commit] {
    &furthest(world).tree
}

fn taken_over(change: &HolderChange) -> bool {
    matches!(change.cause, HolderChangeCause::Takeover { .. })
}

/// A node goes on with the tree when it takes itself to hold it and has not paused it. Another may
/// only when the tree was taken over from it, which it has not heard.
fn one_goes_on(space: &Space, world: &World) -> bool {
    let going = (0..NODES.len()).filter_map(|index| {
        let (holder, epoch) = space.holder(world, index);
        let goes_on = holder == index && world.nodes[index].memory.state != TreeState::Paused;
        goes_on.then_some(epoch)
    });
    let mut going: Vec<_> = going.collect();
    going.sort_unstable();
    let record = &space.applied(&world.log).record;
    going.windows(2).all(|holds| {
        let mut between = record.holder_changes.iter().filter(|change| {
            let began = change.binding.epoch.0;
            holds[0] < began && began <= holds[1]
        });
        between.any(taken_over)
    })
}

fn written_by_holder(space: &Space, world: &World) -> bool {
    let applied = space.applied(&world.log);
    let mut commits = world.nodes.iter().flat_map(|node| &node.tree);
    commits.all(|commit| {
        applied.record.holder_in(Epoch(commit.epoch)) == Some::<NodeId>(node(commit.by).id)
    })
}

/// Two copies that have a commit at one position have the same one, and the same before it. So one
/// begins the other, but for what a takeover left out and the copy has not cut yet.
fn one_line(_: &Space, world: &World) -> bool {
    let nodes = || world.nodes.iter();
    let alike = |a: &Node, b: &Node| {
        let mut both = a
            .line()
            .filter(|(pos, _)| b.line().any(|(other, _)| other == *pos));
        both.next_back().is_none_or(|(pos, _)| {
            let through = usize::try_from(pos.number).unwrap();
            a.tree[..through] == b.tree[..through]
        })
    };
    nodes().all(|a| nodes().all(|b| alike(a, b)))
}

/// What comes next for a copy is taken, or shows what to cut.
fn never_stuck(space: &Space, world: &World) -> bool {
    (0..NODES.len()).all(|index| {
        let (holder, _) = space.holder(world, index);
        let next = (holder != index).then(|| space.step(world, index, holder));
        next.flatten().is_none_or(|(step, _)| match step {
            FollowStep::GoOn { kept, is_next } => is_next || kept < world.nodes[index].end(),
            FollowStep::Pass => false,
        })
    })
}

fn taken_once(_: &Space, world: &World) -> bool {
    let mut taken = BTreeSet::new();
    line(world).iter().all(|commit| match commit.fact {
        Fact::Took(input) => taken.insert(input),
        _ => true,
    })
}

/// Whether `input` waits somewhere, was taken, or was taken in what the tree is told of as a fork.
fn is_known(world: &World, input: Input) -> bool {
    let told = |(number, fork): (usize, &Vec<(CommitPos, Commit)>)| {
        let mut took = fork.iter().map(|(_, commit)| commit.fact);
        took.any(|fact| fact == Fact::Took(input)) && is_known(world, Input::Fork(number))
    };
    world.nodes.iter().any(|node| node.has(input)) || world.forks.iter().enumerate().any(told)
}

/// What the owner asked to go back to may be no part of the tree any more, and the request goes
/// with it then.
fn nothing_lost(_: &Space, world: &World) -> bool {
    let mut accepted = world.accepted.iter();
    accepted.all(|input| {
        let gone = *input == Input::GoBack && !furthest(world).goes_through(world.back_to);
        gone || is_known(world, *input)
    })
}

/// Wherever a request to go back is, waiting or taken, the tree has what it goes back to.
fn goes_back_within(_: &Space, world: &World) -> bool {
    let mut nodes = world.nodes.iter();
    nodes.all(|node| !node.has(Input::GoBack) || node.goes_through(world.back_to))
}

/// Whatever was done in the tree is in the copy of the node that did it, until that node tells the
/// tree of it, in one fork. The tree then learns of the fork as of any input. What was told may
/// stand again, when another takeover goes on from a copy that still had it.
fn told_once(_: &Space, world: &World) -> bool {
    let mut done = world.done.iter();
    done.all(|(pos, by)| {
        let is_it = |(at, commit): (CommitPos, Commit)| at == *pos && commit.by == *by;
        let stands = world.nodes[*by].line().any(is_it);
        let mut forks = world.forks.iter().enumerate();
        let told = forks
            .by_ref()
            .find(|(_, fork)| fork.iter().copied().any(is_it));
        let again = forks.any(|(_, fork)| fork.iter().copied().any(is_it));
        match told {
            Some((number, _)) => !again && is_known(world, Input::Fork(number)),
            None => stands,
        }
    })
}

/// Wherever the tree is held and a halt of it is, the child has its own. Only one that the root
/// took before the tree was taken over may have left the child's behind, among the other inputs
/// that wait where the tree was.
fn halted_whole(space: &Space, world: &World) -> bool {
    (0..NODES.len()).all(|index| {
        let applied = space.control_plane(world, index);
        let this = &world.nodes[index];
        let mut changes = applied.record.holder_changes.iter();
        let mut left_behind = || {
            this.took(Input::Halt) && changes.any(taken_over) && is_known(world, Input::ChildHalt)
        };
        applied.holder().0 != index
            || !this.has(Input::Halt)
            || this.has(Input::ChildHalt)
            || left_behind()
    })
}

fn as_decided(space: &Space, world: &World) -> bool {
    let applied = space.applied(&world.log);
    let changed = applied
        .decisions
        .values()
        .filter(|decision| **decision == Decision::ChangeHolder(Ok(())));
    applied.record.holder_changes.len() == changed.count()
}

/// The tree came back to the node it had left.
fn came_back(_: &Space, world: &World) -> bool {
    line(world)
        .iter()
        .any(|commit| commit.epoch == 3 && commit.by == 0)
}

/// A change arrived at the control plane after its withdrawal.
fn arrived_too_late(_: &Space, world: &World) -> bool {
    let withdrawn = |message: &Message| *message == Message::Withdraw { roam: 0 };
    let mut since = world.log.iter().skip_while(|message| !withdrawn(message));
    since.any(|message| matches!(message, Message::Change { roam: 0, .. }))
}

/// A node that never held the tree accepted the message, and the node it went to took it.
fn message_from_a_third(_: &Space, world: &World) -> bool {
    let [before, there, third] = &world.nodes;
    there.written_in() == 2
        && there.took(Input::Message)
        && third.inbox.contains(&Input::Message)
        && !before.has(Input::Message)
}

/// A change was withdrawn before it was decided, and the root recorded that it stayed and went on.
fn goes_on_after_withdrawal(space: &Space, world: &World) -> bool {
    let applied = space.applied(&world.log);
    let withdrawn = applied
        .decisions
        .values()
        .any(|decision| *decision == Decision::Withdrawn);
    let since = line(world)
        .iter()
        .skip_while(|commit| !matches!(commit.fact, Fact::RoamFailed { .. }));
    withdrawn && since.count() > 1
}

/// The node that is to hold the tree has an input that waited where the tree still is.
fn input_went_ahead(_: &Space, world: &World) -> bool {
    let [here, there, _] = &world.nodes;
    here.memory.handed_over
        && here.applied == 0
        && [here, there]
            .iter()
            .all(|node| node.inbox.contains(&Input::Message))
}

/// The child took the halt it was given where the tree arrived, though the holder before never
/// heard of it.
fn halted_on_arrival(_: &Space, world: &World) -> bool {
    let [before, there, _] = &world.nodes;
    there.written_in() == 2 && there.took(Input::ChildHalt) && !before.has(Input::ChildHalt)
}

fn check(space: Space) {
    let threads = std::thread::available_parallelism().map_or(1, Into::into);
    let checker = space.checker().threads(threads);
    checker.spawn_bfs().join().assert_properties();
}

/// The owner speaks to a tree and halts it while it leaves, a command is lost or late, and a node
/// crashes on the way.
#[test]
fn a_tree_that_leaves_keeps_its_promises_in_every_reachable_state() {
    check(Space {
        reachable: vec![
            (
                "a tree goes on that did not leave",
                goes_on_after_withdrawal,
            ),
            ("an input goes ahead of the tree", input_went_ahead),
            ("a tree is halted where it arrives", halted_on_arrival),
        ],
        ..Space::new(2, &[Input::Message, Input::Halt], [1, 1, 2])
    });
}

/// A tree leaves and comes back, and a command of its first leave arrives after the second.
#[test]
fn a_tree_that_comes_back_keeps_its_promises_in_every_reachable_state() {
    check(Space {
        reachable: vec![
            ("a tree comes back", came_back),
            ("a change arrives after its withdrawal", arrived_too_late),
        ],
        ..Space::new(2, &[Input::Message], [2, 0, 3])
    });
}

/// The owner speaks to a tree from a node that neither held it nor is to hold it.
#[test]
fn a_tree_spoken_to_from_a_third_node_keeps_its_promises_in_every_reachable_state() {
    check(Space {
        reachable: vec![("the tree takes the message there", message_from_a_third)],
        ..Space::new(3, &[Input::Message], [1, 0, 1])
    });
}

/// The tree reads what a node had done in it that a takeover left out.
fn told_of_a_fork(_: &Space, world: &World) -> bool {
    let read = |commit: &Commit| matches!(commit.fact, Fact::Took(Input::Fork(_)));
    line(world).iter().any(read)
}

/// The owner spoke to the tree on both sides of a takeover, and it was answered on each.
fn taken_on_both_sides(_: &Space, world: &World) -> bool {
    let message = Fact::Took(Input::Message);
    let mut forks = world.forks.iter().flatten();
    line(world).iter().any(|commit| commit.fact == message)
        && forks.any(|(_, commit)| commit.fact == message)
}

/// A tree was taken over from a node that had written to it, by one that had nothing of that.
fn passed_over_a_hold(_: &Space, world: &World) -> bool {
    let holds: BTreeSet<_> = line(world).iter().map(|commit| commit.epoch).collect();
    let mut told = world.forks.iter().flatten();
    holds.contains(&1) && holds.contains(&3) && told.any(|(_, commit)| commit.epoch == 2)
}

/// Two nodes asked for the tree in one hold, as two do that see something to do in it at once, and
/// one of them got it.
fn asked_for_at_once(space: &Space, world: &World) -> bool {
    let decisions = &space.applied(&world.log).decisions;
    let refused = Decision::ChangeHolder(Err(ChangeHolderRejection::AnotherHold));
    let is = |expected: &Decision| decisions.values().any(|decision| decision == expected);
    is(&refused) && is(&Decision::ChangeHolder(Ok(())))
}

/// The holder accepted the message and did nothing with it before the tree was taken over, and it
/// was taken all the same.
fn message_was_copied(_: &Space, world: &World) -> bool {
    let holder = &world.nodes[0];
    let message = Fact::Took(Input::Message);
    let elsewhere = |commit: &Commit| commit.fact == message && commit.epoch > 1;
    holder.applied == 0
        && holder.inbox.contains(&Input::Message)
        && line(world).iter().any(elsewhere)
}

/// A root whose change of holder was refused, for the tree had been taken over.
fn taken_over_as_it_left(space: &Space, world: &World) -> bool {
    let applied = space.applied(&world.log);
    let mut decisions = applied.decisions.iter();
    let refused = Decision::ChangeHolder(Err(ChangeHolderRejection::AnotherHold));
    decisions.any(|(command, decision)| *command == change_id(0) && *decision == refused)
}

/// The owner speaks to a tree and halts it on the node that holds it, while another node takes it
/// over; either may crash.
#[test]
fn a_tree_that_is_taken_over_keeps_its_promises_in_every_reachable_state() {
    check(Space {
        takeovers: 1,
        reachable: vec![
            ("the tree is told of a fork", told_of_a_fork),
            ("an input is taken on both sides", taken_on_both_sides),
            ("an input that waited goes on elsewhere", message_was_copied),
        ],
        ..Space::new(2, &[Input::Message, Input::Halt], [0, 1, 1])
    });
}

/// A node that never held the tree was asked to go back to what a takeover left out.
fn asked_a_third_to_go_back(_: &Space, world: &World) -> bool {
    let third = &world.nodes[2];
    third.inbox.contains(&Input::GoBack)
        && line(world).iter().any(|commit| commit.epoch == 2)
        && !furthest(world).goes_through(world.back_to)
}

/// The owner has a tree go back to the last of it on any node, while another takes the tree over
/// that may have less of it.
#[test]
fn a_tree_that_is_to_go_back_keeps_its_promises_in_every_reachable_state() {
    check(Space {
        takeovers: 1,
        reachable: vec![("a third node is asked for a fork", asked_a_third_to_go_back)],
        ..Space::new(3, &[Input::GoBack], [0, 0, 1])
    });
}

/// Two nodes take a tree over one after the other, the second at times with nothing of what the
/// first wrote.
#[test]
fn a_tree_that_is_taken_over_twice_keeps_its_promises_in_every_reachable_state() {
    check(Space {
        takeovers: 2,
        child_rounds: 0,
        reachable: vec![
            ("a takeover passes over a hold", passed_over_a_hold),
            ("two nodes ask for the tree at once", asked_for_at_once),
        ],
        ..Space::new(3, &[Input::Message], [0, 0, 2])
    });
}

/// A tree is taken over by the node it is leaving for, before or after it left.
#[test]
fn a_tree_that_is_taken_over_as_it_leaves_keeps_its_promises_in_every_reachable_state() {
    check(Space {
        takeovers: 1,
        child_rounds: 0,
        reachable: vec![("the change comes too late", taken_over_as_it_left)],
        ..Space::new(2, &[Input::Message], [1, 0, 2])
    });
}
