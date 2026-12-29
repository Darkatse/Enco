//! A channel account between two nodes: one reads what the owner writes from a service and sends
//! the answers there, and the other takes over when that one is away, lets go or starts again.
//! Stateright visits every reachable state and checks in each that one node at most speaks to the
//! service, and that what the service let go of is not with one node alone.
//!
//! The first node runs the Session that answers, and has its history. The second copies that, and
//! each copies what the other commits to the account, all of it or a part. Commands are late or
//! lost. How long a node goes on while it is away is no matter here: it stops at some moment, and
//! the other waits for that, which the model of the lease shows.
#![expect(clippy::unwrap_used, reason = "test helpers fail by panicking")]
use crate::support::*;
use enco_core::{AbsenceId, ChannelAccount, CommitPos, Epoch, NodeId};
use enco_space::{
    AccountRecord, Attendance, Command, CommandBody, Control, FollowStep, Told, Turn, follow,
    gives_way, turn,
};
use stateright::{Checker, Model, Property};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, RwLock},
};

/// The nodes, by number, in the order the owner lists them for the account.
const NODES: [u32; 2] = [100, 101];
/// The node that has the history.
const ANSWERS: usize = 0;

/// What the checker may do at most.
struct Space {
    founded: Control,
    /// What the control plane comes to after each line of commands.
    applied: RwLock<BTreeMap<Vec<Message>, Arc<Control>>>,
    longest_log: usize,
    /// Which node has taken the account when the checker begins.
    first: usize,
    /// How many messages the owner writes.
    messages: u8,
    /// How often a node may lose contact, start again, or be gone for good.
    partings: usize,
    restarts: usize,
    deaths: usize,
    /// What some reachable state must show, so that the promises are not kept vacuously.
    reachable: Vec<(&'static str, Predicate)>,
}

type Predicate = fn(&Space, &World) -> bool;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct World {
    /// The agreed order of the commands.
    log: Vec<Message>,
    /// The commands on their way to it, each of which may arrive late or never.
    sent: BTreeSet<Message>,
    /// How many messages the owner has written.
    written: u8,
    /// How many of them the service has let go of, for a node read on after them.
    let_go: u8,
    /// Those it let go of while one node alone had them, which the control plane had confirmed
    /// since it got them.
    with_one: BTreeSet<u8>,
    /// How often the owner was shown the answer to each.
    shown: BTreeMap<u8, u8>,
    nodes: [Node; 2],
    faults: Faults,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
struct Faults {
    partings: usize,
    restarts: usize,
    deaths: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Message {
    Absent {
        node: usize,
    },
    Back {
        node: usize,
        number: u64,
    },
    Take {
        after: Option<u64>,
        node: usize,
        absence: Option<(usize, u64)>,
    },
    Release {
        held: u64,
        end: Option<(u64, u64)>,
    },
}

/// A commit to the account.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Commit {
    /// It accepted this message of the owner's.
    Got(u8),
    /// The answer to it is about to be sent.
    Sending(u8),
    /// What came of that is recorded.
    Sent(u8),
    /// Neither: only its state is new.
    Else,
}

/// What the connection goes on from, which each commit makes anew.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
struct State {
    /// The commit that led to it.
    after: Option<(u64, u64)>,
    /// How many of the messages it reads on after.
    accepted: u8,
    /// The answer that is being sent: what came of it is not recorded.
    sending: Option<u8>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
struct Node {
    /// How much of the log it has applied.
    applied: usize,
    parted: bool,
    dead: bool,
    /// Whether the time in which it goes on without being confirmed has run out.
    lapsed: bool,
    /// What it has of the account: each commit with the hold it was made in.
    line: Vec<(u64, Commit)>,
    /// The state it would go on from. It may have later commits, whose state it does not have.
    state: State,
    /// The messages that wait here for the Session.
    inbox: BTreeSet<u8>,
    /// The messages the Session has taken, in order, as this node has its history.
    history: Vec<u8>,
    /// The hold it asked for, by the one that it is to follow: it serves the account only in one
    /// that it asked for since it started.
    asked: Option<Option<u64>>,
    /// The hold it serves the account in.
    serves: Option<u64>,
    /// The hold it let go of, as long as it has not read that this was decided.
    released: Option<u64>,
    /// Whether it sent the answer that it is about to record; none when it sends none now.
    sending: Option<bool>,
    /// Whether it was asked to let go of the account.
    leaving: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Step {
    /// The owner writes a message.
    Write,
    /// The control plane takes a command that was sent.
    Arrive(Message),
    /// Whoever orders the commands notices that a node is away.
    Notice(usize),
    Apply(usize),
    Part(usize),
    Mend(usize),
    Die(usize),
    Restart(usize),
    /// A node that was not confirmed for long goes on with nothing.
    Lapse(usize),
    /// The control plane confirms a node.
    Confirm(usize),
    /// A node that reads that it is absent says that it is back.
    Return(usize),
    Take(usize),
    /// A node asks the other to let go of the account.
    Ask(usize),
    Release(usize),
    /// The node that serves the account reads on, so the service lets go of what came before.
    Read(usize),
    /// The Session takes a message.
    Consume,
    /// The second node hands the first a message that waits.
    Forward,
    CopyHistory,
    /// A node copies the next commits that the other has of the account, as many as this.
    CopyAccount(usize, usize),
    /// The three steps of sending an answer.
    Begin(usize),
    Send(usize),
    Settle(usize),
}

fn node(index: usize) -> NodeId {
    id(NODES[index])
}

fn index(node: NodeId) -> usize {
    (0..NODES.len())
        .find(|index| self::node(*index) == node)
        .unwrap()
}

fn account() -> ChannelAccount {
    ChannelAccount::new("telegram", "42")
}

fn position((epoch, number): (u64, u64)) -> CommitPos {
    CommitPos {
        epoch: Epoch(epoch),
        number,
    }
}

impl Message {
    fn body(&self) -> CommandBody {
        let absence = |(index, number): (usize, u64)| AbsenceId {
            node: node(index),
            number,
        };
        match self {
            Self::Absent { node: index } => CommandBody::BeginAbsence {
                node: node(*index),
                since: at(0),
            },
            Self::Back {
                node: index,
                number,
            } => CommandBody::EndAbsence {
                absence: absence((*index, *number)),
                at: at(0),
            },
            Self::Take {
                after,
                node: index,
                absence: by,
            } => CommandBody::TakeAccount {
                account: account(),
                after: after.map(Epoch),
                node: node(*index),
                absence: by.map(absence),
            },
            Self::Release { held, end } => CommandBody::ReleaseAccount {
                account: account(),
                held: Epoch(*held),
                end: end.map(position),
            },
        }
    }
}

impl Node {
    /// Where the last commit it has stands.
    fn end(&self) -> Option<(u64, u64)> {
        let (epoch, _) = self.line.last()?;
        Some((*epoch, self.line.len() as u64))
    }

    /// The last commit it has that does not stand after `end`.
    fn last_through(&self, end: Option<CommitPos>) -> Option<CommitPos> {
        let end = end?;
        let numbered = (1..).zip(&self.line);
        let positions = numbered.map(|(number, (epoch, _))| position((*epoch, number)));
        positions.take_while(|pos| *pos <= end).last()
    }

    /// Commit this to the account in the hold it serves it in.
    fn commit(&mut self, commit: Commit) {
        self.line.push((self.serves.unwrap(), commit));
        let state = &mut self.state;
        match commit {
            Commit::Got(message) => {
                state.accepted = message + 1;
            }
            Commit::Sending(message) => state.sending = Some(message),
            Commit::Sent(_) => state.sending = None,
            Commit::Else => {}
        }
        self.state.after = self.end();
    }

    /// The message whose answer comes next: the first in the history here of whose answer it does
    /// not have what came. Whether this node ever heard that it was accepted is no matter.
    fn next_answer(&self) -> Option<u8> {
        let mut answered = self.history.iter().copied();
        answered.find(|message| !self.has(Commit::Sent(*message)))
    }

    /// Whether it has this commit to the account, in whichever hold it was made.
    fn has(&self, commit: Commit) -> bool {
        self.line.iter().any(|(_, known)| *known == commit)
    }

    fn knows(&self, message: u8) -> bool {
        self.inbox.contains(&message) || self.history.contains(&message)
    }

    fn in_contact(&self) -> bool {
        !self.parted && !self.dead
    }

    /// Forget what is not in the database.
    fn restart(&mut self) {
        self.lapsed = true;
        self.asked = None;
        self.released = None;
        self.stop();
    }

    /// Serve the account no more.
    fn stop(&mut self) {
        self.serves = None;
        self.sending = None;
        self.leaving = false;
    }
}

impl Space {
    /// Two full nodes, neither of which has a vote that the other needs; `first` serves the
    /// account.
    fn new(first: usize, messages: u8, longest_log: usize) -> Self {
        let mut founded = Control::default();
        let commands = [found(1), join(2, member(NODES[1], "vps"), &[], &NODES)];
        founded.apply(&commands, &BTreeSet::new()).unwrap();
        Self {
            founded,
            applied: RwLock::default(),
            first,
            longest_log: longest_log + 1,
            messages,
            partings: 0,
            restarts: 0,
            deaths: 0,
            reachable: Vec::new(),
        }
    }

    fn control(&self, log: &[Message]) -> Arc<Control> {
        if let Some(control) = self.applied.read().unwrap().get(log) {
            return control.clone();
        }
        let mut control = self.founded.clone();
        let commands: Vec<Command> = (10..)
            .zip(log)
            .map(|(at, message)| command(at, message.body()))
            .collect();
        control.apply(&commands, &BTreeSet::new()).unwrap();
        let control = Arc::new(control);
        let mut known = self.applied.write().unwrap();
        known.insert(log.to_vec(), control.clone());
        control
    }

    /// The control plane as the node `index` has it.
    fn seen(&self, world: &World, index: usize) -> Arc<Control> {
        self.control(&world.log[..world.nodes[index].applied])
    }

    /// Whether the node `index` may send the service a request now.
    fn speaks(&self, world: &World, index: usize) -> bool {
        let (this, control) = (&world.nodes[index], self.seen(world, index));
        !this.dead
            && !this.lapsed
            && absence(&control, index).is_none()
            && this.serves.is_some()
            && this.serves == held_by(&control, index)
    }

    /// How the node `other` stands, as the one that has `control` sees it. By the time that one
    /// counts it as gone, it has stopped.
    fn attendance(&self, world: &World, control: &Control, other: NodeId) -> Attendance {
        match absence(control, index(other)) {
            None => Attendance::There { steady: true },
            Some(absence) => Attendance::Away {
                absence,
                gone: world.nodes[index(other)].lapsed,
            },
        }
    }

    /// Whose turn it is, as the node `index` has it.
    fn turn(&self, world: &World, index: usize) -> Turn {
        let control = self.seen(world, index);
        let stands = |other| self.attendance(world, &control, other);
        let listed = NODES.map(id);
        let record = control.account(&account());
        turn(node(index), &listed, record, stands, false)
    }

    /// The takeover of the account that the node `index` may ask for now: it is its turn, and it
    /// has all that the node which let go of the account left, unless that one is gone since.
    fn take(&self, world: &World, index: usize) -> Option<Message> {
        let this = &world.nodes[index];
        let Turn::Take { absence, .. } = self.turn(world, index) else {
            return None;
        };
        let control = self.seen(world, index);
        let record = control.account(&account());
        if let Some(AccountRecord {
            hold,
            released: Some(released),
            ..
        }) = record
        {
            let is_whole = this.end().map(position) >= released.end;
            let left = self.attendance(world, &control, hold.node);
            let is_gone = matches!(left, Attendance::Away { gone: true, .. });
            if !is_whole && !is_gone {
                return None;
            }
        }
        Some(Message::Take {
            after: record.map(|record| record.hold.epoch.0),
            node: index,
            absence: absence.map(|absence| (self::index(absence.node), absence.number)),
        })
    }

    /// What the node `to` has of the account once it copied the next `count` commits that the other
    /// has; none when there are not as many.
    ///
    /// It takes nothing while the other has taken a message into its history that this one has
    /// neither there nor waiting.
    fn copied(&self, world: &World, to: usize, count: usize) -> Option<Node> {
        let (mut this, from) = (world.nodes[to].clone(), &world.nodes[1 - to]);
        let control = self.seen(world, to);
        let hold = control.account(&account())?.hold;
        let numbered: Vec<_> = (1..).zip(&from.line).collect();
        let known = |(number, (epoch, _)): &&(u64, &(u64, Commit))| {
            let pos = position((*epoch, *number));
            pos.epoch <= hold.epoch && Some(pos) > this.end().map(position)
        };
        let follows: Vec<_> = numbered.iter().filter(known).collect();
        let told = follows.get(..count)?;
        let (number, (epoch, _)) = told.first()?;
        let previous = number.checked_sub(2).and_then(|before| {
            let (epoch, _) = from.line.get(usize::try_from(before).unwrap())?;
            Some(position((*epoch, number - 1)))
        });
        let step = follow(
            node(to),
            hold,
            this.end().map(position),
            this.last_through(previous),
            Told {
                pos: position((*epoch, *number)),
                previous,
            },
        );
        let FollowStep::GoOn { kept, is_next } = step else {
            return None;
        };
        assert!(is_next, "what follows the copy is told in order");
        this.line
            .truncate(kept.map_or(0, |kept| usize::try_from(kept.number).unwrap()));
        let is_behind = this.history.len() < from.history.len();
        for (_, (epoch, commit)) in told {
            if let Commit::Got(message) = commit
                && !this.knows(*message)
            {
                if from.inbox.contains(message) {
                    this.inbox.insert(*message);
                } else if is_behind {
                    return None;
                }
            }
            this.line.push((*epoch, *commit));
        }
        if this.end() == from.state.after {
            this.state = from.state.clone();
        }
        Some(this)
    }

    /// Have the node `index` serve the account once it reads that it got the hold it asked for, and
    /// stop once it reads that it holds it no longer.
    fn follow_control(&self, world: &mut World, index: usize) {
        let control = self.seen(world, index);
        let held = held_by(&control, index);
        let latest = control.account(&account());
        let latest = latest.map(|record| record.hold.epoch.0);
        let this = &mut world.nodes[index];
        if this.serves.is_some() && this.serves != held {
            this.stop();
        }
        this.released = this.released.filter(|released| held == Some(*released));
        let Some(after) = this.asked.filter(|after| *after != latest) else {
            return;
        };
        this.asked = None;
        if let Some(held) = held.filter(|held| *held == after.unwrap_or(0) + 1) {
            this.serves = Some(held);
            // The answer that was on its way then may have arrived, so it is not sent again.
            match this.state.sending {
                Some(message) if this.has(Commit::Sent(message)) => {
                    this.state.sending = None;
                    this.commit(Commit::Else);
                }
                Some(message) => this.commit(Commit::Sent(message)),
                None => {}
            }
        }
    }
}

/// The absence the node `index` is in by `control`.
fn absence(control: &Control, index: usize) -> Option<AbsenceId> {
    control.member_record(node(index)).unwrap().absent()
}

/// Whether a node let go of the account, and none has taken it since, by `control`.
fn held_by_no_one(control: &Control) -> bool {
    let record = control.account(&account());
    record.is_some_and(|record| record.holder().is_none())
}

/// The hold in which the node `index` holds the account by `control`.
fn held_by(control: &Control, index: usize) -> Option<u64> {
    let record = control.account(&account())?;
    (record.holder() == Some(node(index))).then_some(record.hold.epoch.0)
}

impl World {
    fn are_in_contact(&self) -> bool {
        self.nodes.iter().all(Node::in_contact)
    }

    /// The messages the service would let go of if the node `index` read on, each with whether the
    /// other node has it.
    fn lets_go(&self, index: usize) -> impl Iterator<Item = (u8, bool)> {
        let (this, other) = (&self.nodes[index], &self.nodes[1 - index]);
        (self.let_go..this.state.accepted).map(|message| {
            // One that a takeover left out is with this node alone, as far as it can tell.
            let got = |(_, (_, commit)): &(u64, &(u64, Commit))| *commit == Commit::Got(message);
            let at = (1..).zip(&this.line).find(got);
            let copied =
                at.is_some_and(|(number, (epoch, _))| other.end() >= Some((*epoch, number)));
            (message, copied)
        })
    }

    /// What the node `index` may do with what it serves.
    fn serving_steps(&self, space: &Space, index: usize, steps: &mut Vec<Step>) {
        let this = &self.nodes[index];
        if space.speaks(self, index) {
            // It reads on once another node has what it read, or the control plane confirms it
            // after that: then it is not the one that is away.
            let may_read_on = this.in_contact() || self.lets_go(index).all(|(_, copied)| copied);
            let accepted = this.state.accepted;
            let is_more = self.written > accepted || self.let_go < accepted;
            if may_read_on && is_more && !this.leaving {
                steps.push(Step::Read(index));
            }
            if this.sending.is_none() && this.next_answer().is_some() && !this.leaving {
                steps.push(Step::Begin(index));
            }
            if this.sending == Some(false) {
                steps.push(Step::Send(index));
            }
        }
        if this.sending == Some(true) {
            steps.push(Step::Settle(index));
        }
        if this.leaving && this.sending.is_none() {
            steps.push(Step::Release(index));
        }
    }
}

impl Model for Space {
    type State = World;
    type Action = Step;

    fn init_states(&self) -> Vec<World> {
        let taken = Message::Take {
            after: None,
            node: self.first,
            absence: None,
        };
        let mut nodes = [Node::default(), Node::default()];
        nodes.iter_mut().for_each(|node| node.applied = 1);
        nodes[self.first].serves = Some(1);
        vec![World {
            log: vec![taken],
            sent: BTreeSet::new(),
            written: 0,
            let_go: 0,
            with_one: BTreeSet::new(),
            shown: BTreeMap::new(),
            nodes,
            faults: Faults::default(),
        }]
    }

    fn actions(&self, world: &World, steps: &mut Vec<Step>) {
        let decided = self.control(&world.log);
        if world.written < self.messages {
            steps.push(Step::Write);
        }
        if world.log.len() < self.longest_log {
            steps.extend(world.sent.iter().cloned().map(Step::Arrive));
        }
        if world.are_in_contact() {
            let [first, second] = &world.nodes;
            if second.inbox.iter().any(|message| !first.knows(*message)) {
                steps.push(Step::Forward);
            }
            if second.history.len() < first.history.len() {
                steps.push(Step::CopyHistory);
            }
        }
        if !world.nodes[ANSWERS].dead && !world.nodes[ANSWERS].inbox.is_empty() {
            steps.push(Step::Consume);
        }
        for (index, this) in world.nodes.iter().enumerate() {
            if this.dead || this.parted {
                let room = world.log.len() < self.longest_log;
                if room && absence(&decided, index).is_none() {
                    steps.push(Step::Notice(index));
                }
                if !this.lapsed {
                    steps.push(Step::Lapse(index));
                }
            }
            if this.dead {
                continue;
            }
            if world.faults.restarts < self.restarts {
                steps.push(Step::Restart(index));
            }
            if world.faults.deaths < self.deaths {
                steps.push(Step::Die(index));
            }
            if this.serves.is_some() {
                world.serving_steps(self, index, steps);
            }
            if this.parted {
                steps.push(Step::Mend(index));
                continue;
            }
            if world.faults.partings < self.partings {
                steps.push(Step::Part(index));
            }
            let control = self.seen(world, index);
            let away = absence(&control, index);
            if this.applied < world.log.len() {
                steps.push(Step::Apply(index));
            } else if this.lapsed && away.is_none() {
                steps.push(Step::Confirm(index));
            }
            if let Some(AbsenceId { number, .. }) = away
                && !world.sent.contains(&Message::Back {
                    node: index,
                    number,
                })
            {
                steps.push(Step::Return(index));
            }
            if this.serves.is_none() && this.released.is_none() && away.is_none() {
                let room = world.log.len() < self.longest_log;
                if room && this.asked.is_none() && self.take(world, index).is_some() {
                    steps.push(Step::Take(index));
                }
                let other = &world.nodes[1 - index];
                if let Turn::Ask(_) = self.turn(world, index)
                    && other.in_contact()
                    && other.serves.is_some()
                    && !other.leaving
                {
                    steps.push(Step::Ask(index));
                }
            }
            if world.are_in_contact() {
                let longest = world.nodes[1 - index].line.len();
                let some =
                    (1..=longest).filter(|count| self.copied(world, index, *count).is_some());
                steps.extend(some.map(|count| Step::CopyAccount(index, count)));
            }
        }
    }

    fn next_state(&self, world: &World, step: Step) -> Option<World> {
        let mut world = world.clone();
        match step {
            Step::Write => world.written += 1,
            Step::Arrive(message) => {
                world.sent.remove(&message);
                world.log.push(message);
            }
            Step::Notice(node) => world.log.push(Message::Absent { node }),
            Step::Apply(index) => {
                world.nodes[index].applied += 1;
                self.follow_control(&mut world, index);
            }
            Step::Part(index) => {
                world.faults.partings += 1;
                world.nodes[index].parted = true;
            }
            Step::Mend(index) => world.nodes[index].parted = false,
            Step::Die(index) => {
                world.faults.deaths += 1;
                world.nodes[index].dead = true;
                world.nodes[index].stop();
            }
            Step::Restart(index) => {
                world.faults.restarts += 1;
                world.nodes[index].restart();
            }
            Step::Lapse(index) => world.nodes[index].lapsed = true,
            Step::Confirm(index) => world.nodes[index].lapsed = false,
            Step::Return(index) => {
                let absence = absence(&self.seen(&world, index), index).unwrap();
                world.sent.insert(Message::Back {
                    node: index,
                    number: absence.number,
                });
            }
            Step::Take(index) => {
                let take = self.take(&world, index).unwrap();
                if let Message::Take { after, .. } = &take {
                    world.nodes[index].asked = Some(*after);
                }
                world.sent.insert(take);
            }
            Step::Ask(asks) => {
                let holder = 1 - asks;
                let control = self.seen(&world, holder);
                let stands = |other| self.attendance(&world, &control, other);
                let listed = NODES.map(id);
                world.nodes[holder].leaving = gives_way(node(holder), node(asks), &listed, stands);
            }
            Step::Release(index) => {
                let this = &mut world.nodes[index];
                let (held, end) = (this.serves.unwrap(), this.end());
                this.stop();
                this.released = Some(held);
                world.sent.insert(Message::Release { held, end });
            }
            Step::Read(index) => read(&mut world, index),
            Step::Consume => {
                let this = &mut world.nodes[ANSWERS];
                let message = this.inbox.pop_first().unwrap();
                this.history.push(message);
            }
            Step::Forward => {
                let [first, second] = &mut world.nodes;
                let next = second.inbox.iter().find(|message| !first.knows(**message));
                first.inbox.insert(*next.unwrap());
            }
            Step::CopyHistory => {
                let [first, second] = &mut world.nodes;
                let next = first.history[second.history.len()];
                second.history.push(next);
                second.inbox.remove(&next);
            }
            Step::CopyAccount(index, count) => {
                world.nodes[index] = self.copied(&world, index, count).unwrap();
            }
            Step::Begin(index) => {
                let this = &mut world.nodes[index];
                let message = this.next_answer().unwrap();
                this.commit(Commit::Sending(message));
                this.sending = Some(false);
            }
            Step::Send(index) => {
                let this = &mut world.nodes[index];
                let message = this.state.sending.unwrap();
                *world.shown.entry(message).or_default() += 1;
                this.sending = Some(true);
            }
            Step::Settle(index) => {
                let this = &mut world.nodes[index];
                this.commit(Commit::Sent(this.state.sending.unwrap()));
                this.sending = None;
            }
        }
        Some(world)
    }

    fn properties(&self) -> Vec<Property<Self>> {
        let reachable = self.reachable.iter();
        let always: [(_, Predicate); 5] = [
            ("only the holder speaks to the service", holder_speaks),
            (
                "a node has what it reads on after",
                has_what_it_reads_on_after,
            ),
            ("what the service let go of is with both", with_both),
            (
                "each message is accepted once, and has one outcome",
                recorded_once,
            ),
            ("an account that was let go of can be taken", next_may_take),
        ];
        let always = always.into_iter();
        always
            .map(|(name, holds)| Property::always(name, holds))
            .chain(reachable.map(|(name, reached)| Property::sometimes(name, *reached)))
            .chain([Property::always("no answer is shown twice", shown_once)])
            .collect()
    }
}

/// The node `index` reads on: the service lets go of what the node has, and gives it the next
/// message, if there is one.
fn read(world: &mut World, index: usize) {
    if world.nodes[index].in_contact() {
        let alone: Vec<_> = world.lets_go(index).filter(|(_, copied)| !copied).collect();
        world
            .with_one
            .extend(alone.iter().map(|(message, _)| *message));
    }
    let this = &mut world.nodes[index];
    world.let_go = world.let_go.max(this.state.accepted);
    let next = world.let_go;
    if next < world.written && this.has(Commit::Got(next)) {
        this.state.accepted = next + 1;
        this.commit(Commit::Else);
    } else if next < world.written {
        this.commit(Commit::Got(next));
        if !this.knows(next) {
            this.inbox.insert(next);
        }
    }
}

/// Whoever may speak to the service is the node that holds the account by everything decided so
/// far, also what that node has not heard.
fn holder_speaks(space: &Space, world: &World) -> bool {
    let decided = space.control(&world.log);
    (0..NODES.len())
        .filter(|index| space.speaks(world, *index))
        .all(|index| world.nodes[index].serves == held_by(&decided, index))
}

/// A node has each message that it is to read on after, or it would pass over one. Those aside that
/// the service let go of while the other node alone had them.
fn has_what_it_reads_on_after(_: &Space, world: &World) -> bool {
    world.nodes.iter().all(|node| {
        let mut accepted =
            (0..node.state.accepted).filter(|message| !world.with_one.contains(message));
        accepted.all(|message| node.knows(message))
    })
}

/// Both nodes have what the service let go of, so either may be gone for good. Where no other node
/// had it in time, the control plane confirmed the one that did after it got it.
fn with_both(_: &Space, world: &World) -> bool {
    let let_go = (0..world.let_go).filter(|message| !world.with_one.contains(message));
    let mut both = let_go.map(|message| world.nodes.iter().all(|node| node.knows(message)));
    both.all(|both| both)
}

/// The table of commits takes neither twice. A node that sent an answer when it has what came of
/// sending it before would record another outcome.
fn recorded_once(_: &Space, world: &World) -> bool {
    let at_most_once = |commit: Commit| {
        world.nodes.iter().all(|node| {
            let same = node.line.iter().filter(|(_, known)| *known == commit);
            same.count() <= 1
        })
    };
    (0..world.written)
        .all(|message| at_most_once(Commit::Got(message)) && at_most_once(Commit::Sent(message)))
}

/// Once a node has let go of the account, the other does not wait for ever: when the two are in
/// contact and there is nothing more to tell it, it may take the account.
fn next_may_take(space: &Space, world: &World) -> bool {
    let [first, second] = &world.nodes;
    let all_told = world.are_in_contact() && first.history.len() == second.history.len();
    let mut nodes = (0..NODES.len()).filter(|index| {
        let is_let_go = held_by_no_one(&space.seen(world, *index));
        let has_heard = world.nodes[*index].applied == world.log.len();
        is_let_go && has_heard && space.copied(world, *index, 1).is_none()
    });
    !all_told || nodes.all(|index| space.take(world, index).is_some())
}

/// While every node is in contact and none starts again, the owner is shown each answer once.
/// Otherwise the node that takes over may not know that it was.
fn shown_once(_: &Space, world: &World) -> bool {
    world.faults != Faults::default() || world.shown.values().all(|shown| *shown <= 1)
}

/// Every message was answered, by both nodes in turn.
fn answered_by_both(space: &Space, world: &World) -> bool {
    let speakers: BTreeSet<_> = world.nodes[0].line.iter().map(|(hold, _)| *hold).collect();
    speakers.len() > 1 && world.shown.len() == usize::from(space.messages)
}

/// The second node took the account over, and the service let go of a message it accepted since.
fn goes_on_elsewhere(space: &Space, world: &World) -> bool {
    let (second, held) = (&world.nodes[1], held_by(&space.control(&world.log), 1));
    held.is_some_and(|held| held > 1)
        && second
            .line
            .last()
            .is_some_and(|(hold, _)| Some(*hold) == held)
        && world.let_go == space.messages
}

/// The account was taken over from the first node, and that one let go of nothing since.
fn there_and_back(_: &Space, world: &World) -> bool {
    world.nodes[0].serves == Some(3) && world.nodes[1].serves.is_none()
}

/// The node that served the account first serves it in a hold it began after it started again.
fn taken_anew(space: &Space, world: &World) -> bool {
    world.faults.restarts > 0 && world.nodes[space.first].serves == Some(2)
}

/// A node read on only because the control plane confirmed it.
fn read_on_alone(_: &Space, world: &World) -> bool {
    !world.with_one.is_empty()
}

fn check(space: Space) {
    let threads = std::thread::available_parallelism().map_or(1, Into::into);
    let checker = space.checker().threads(threads);
    checker.spawn_bfs().join().assert_properties();
}

/// The node that comes first asks the other to let go of the account, while the owner goes on
/// writing.
#[test]
fn an_account_goes_back_without_losing_or_repeating_anything() {
    check(Space {
        reachable: vec![("both answer in turn", answered_by_both)],
        ..Space::new(1, 2, 2)
    });
}

/// The node that serves the account loses contact with the other, may be back, and may have the
/// account again.
#[test]
fn an_account_goes_on_while_its_node_is_away_and_comes_back() {
    check(Space {
        partings: 1,
        reachable: vec![
            ("the account goes on elsewhere", goes_on_elsewhere),
            ("a node reads on alone", read_on_alone),
            ("the account is there and back", there_and_back),
        ],
        ..Space::new(0, 1, 5)
    });
}

/// Either node starts again, whatever it had on its way: a request for the account, letting go of
/// it, or an answer.
#[test]
fn an_account_goes_on_when_a_node_starts_again() {
    for first in [0, 1] {
        check(Space {
            restarts: 1,
            reachable: vec![("a node takes it anew", taken_anew)],
            ..Space::new(first, 1, 3)
        });
    }
}

/// Either node is gone for good at any moment.
#[test]
fn what_the_owner_wrote_survives_a_node() {
    for first in [0, 1] {
        check(Space {
            deaths: 1,
            reachable: vec![("the account goes on elsewhere", |space, world| {
                world.nodes[space.first].dead && world.nodes[1 - space.first].serves.is_some()
            })],
            ..Space::new(first, 2, 2)
        });
    }
}
