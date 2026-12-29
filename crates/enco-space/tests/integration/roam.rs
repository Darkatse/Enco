//! A tree goes between three nodes, or is taken over by one, while its owner speaks to it and halts
//! it from any of them. Commands to the control plane are lost, repeated and late, and a node
//! crashes. Stateright visits every reachable state and checks in each that at most one node goes
//! on with a tree that was not taken over, that the copies of the tree are one line but for what a
//! takeover left out of it, and that nothing accepted for it or done in it is lost, or counted
//! twice.
//!
//! What a node decides from its Log, its copy and the control plane it asks the functions that a
//! store and an actor ask. How an actor pauses its tree, and what it does step by step, is modelled
//! here.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "test helpers fail by panicking"
)]
mod promises;

use crate::support::*;
use enco_core::{
    ArrivalCause, CommandId, CommitPos, ContentHash, Entry, EntryBody, Epoch, Event, EventBody,
    EventId, EventSource, ForkNotice, ForkRecord, Halt, HolderChangeCause, IfTaken, LogPos, NodeId,
    NodeRef, RoamFailure, RoundId, RunId, Seq, SessionRef, TakeoverBy, WorkingDir, unsettled_roam,
};
use enco_space::{
    ChangeHolderRejection, Command, CommandBody, Control, Decision, FollowStep, HolderChange,
    NodeSession, NodeSessions, RootRecord, Told, align, follow,
};
use stateright::{Checker, Model, Property};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, RwLock},
};

const MAIN: u32 = 10;
const CHILD: u32 = 11;
/// The nodes, by number; the first founded the Space and created the root.
const NODES: [u32; 3] = [100, 101, 102];

/// What the checker may do at most.
struct Space {
    /// The control plane before the tree first leaves.
    founded: Control,
    /// What it comes to after each run of commands it was asked for.
    applied: RwLock<BTreeMap<Vec<Message>, Arc<Applied>>>,
    /// How many of the nodes take part.
    nodes: usize,
    /// What the owner may send.
    inputs: Vec<Input>,
    roams: usize,
    takeovers: usize,
    crashes: usize,
    longest_log: usize,
    /// How many Rounds the child may finish in one line of the tree.
    child_rounds: usize,
    /// What some reachable state must show, so that the promises are not kept vacuously.
    reachable: Vec<(&'static str, Predicate)>,
}

type Predicate = fn(&Space, &World) -> bool;

/// A node's control plane.
struct Applied {
    control: Control,
    /// The tree, as it is held then.
    record: RootRecord,
    decisions: BTreeMap<CommandId, Decision>,
}

impl Applied {
    /// The node that holds the tree, and which hold that is.
    fn holder(&self) -> (usize, u64) {
        let binding = self.record.binding();
        let index = (0..NODES.len()).find(|index| node(*index).id == binding.node);
        (index.unwrap(), binding.epoch.0)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct World {
    /// The agreed order of the commands about the tree.
    log: Vec<Message>,
    /// The commands on their way to the control plane: each may arrive never, late and again.
    sent: BTreeSet<Message>,
    nodes: [Node; 3],
    /// The inputs that some node accepted from the owner.
    accepted: BTreeSet<Input>,
    /// Where the owner asked to go back to.
    back_to: Option<CommitPos>,
    /// How many roams were started and takeovers asked for, each of which has its number.
    asked: [usize; 2],
    /// What each node told the tree of that it had done and a takeover had left out, by number.
    forks: Vec<Vec<(CommitPos, Commit)>>,
    /// Everything done in the tree that its Sessions are to know of.
    done: BTreeSet<(CommitPos, usize)>,
    crashes: usize,
}

/// A command about the tree, with the number of the roam or takeover it is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Message {
    Change { roam: usize, held: u64, to: usize },
    Withdraw { roam: usize },
    TakeOver { number: usize, held: u64, to: usize },
}

/// An input for a Session of the tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Input {
    /// The owner's message for the root.
    Message,
    /// The owner's request to go back to the last commit the tree had where they asked.
    GoBack,
    /// The owner's halt of the whole tree.
    Halt,
    /// That halt, as the child is given it.
    ChildHalt,
    /// What a node had done that a takeover left out, by the number of the fork.
    Fork(usize),
}

/// One commit to the tree, and the node that made it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Commit {
    epoch: u64,
    by: usize,
    fact: Fact,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Fact {
    /// A Session took an input; one that is no halt starts a Round.
    Took(Input),
    /// The child finished a Round.
    Worked,
    /// The root is to go to another node.
    Asked {
        to: usize,
    },
    RoamStarted {
        to: usize,
        roam: usize,
    },
    RoamFailed {
        to: usize,
    },
    HolderChanged,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
struct Node {
    /// How much of the log of commands it has applied.
    applied: usize,
    /// The commits to the tree it has.
    tree: Vec<Commit>,
    inbox: BTreeSet<Input>,
    memory: Memory,
}

/// What a crash loses.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
struct Memory {
    state: TreeState,
    /// Whether the child is in the middle of a Round.
    child_works: bool,
    /// Whether the change of holder may have been handed over.
    handed_over: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
enum TreeState {
    #[default]
    Going,
    Pausing,
    Paused,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Step {
    /// The control plane takes a command that was sent, which may arrive again.
    Arrive(Message),
    /// A node applies the next command.
    Apply(usize),
    /// A node takes the next commit to the tree from the one it takes to hold it.
    Follow(usize),
    /// A node that has every commit takes the inputs that wait at the one it takes to hold the
    /// tree.
    TakeInputs(usize),
    /// A node accepts an input from the owner, in one transaction with looking whether what it goes
    /// back to is there.
    Accept(usize, Input),
    /// A node hands the inputs that wait to the one it takes to hold the tree.
    HandOver(usize),
    /// A node takes the tree over, for the owner or for the absence of its holder, and first takes
    /// what another has of it.
    TakeOver { by: usize, with: Option<usize> },
    /// A node stops and starts again.
    Crash(usize),
    /// The holder does something.
    Act(usize, Act),
}

/// What the Sessions of the tree do on the node that takes itself to hold it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Act {
    /// Each Session writes that it goes on here.
    HolderChanged,
    /// The child starts a Round.
    ChildStarts,
    /// The child finishes it.
    ChildFinishes,
    /// A Session takes an input: a halt between two Rounds, and any other in one.
    Take(Input),
    /// The root is asked to go to another node, or decides to.
    Ask(usize),
    /// The root begins to leave.
    Pause,
    /// Nothing is done in the tree any more: it pauses, and the root writes that it leaves.
    Start,
    /// The root hands over the change of holder, once the other node has everything.
    ChangeHolder,
    /// The root gives up before that: a halt came first, or the other node takes too long.
    GiveUp,
    /// The root withdraws the change, of which no decision came.
    Withdraw,
    /// The root reads that the tree stays.
    Stay,
}

impl Input {
    fn event(self) -> Event {
        let halt = Event {
            id: id(2),
            session: session(MAIN),
            source: EventSource::Cli,
            body: EventBody::Halt(Halt {
                root: main(),
                by: None,
            }),
            received_at: at(0),
        };
        match self {
            Self::GoBack => Event {
                id: id(4),
                body: EventBody::Backtrack { to: None },
                ..halt
            },
            Self::Message => Event {
                id: id(1),
                body: EventBody::UserMessage {
                    text: "go on".into(),
                    attachments: vec![],
                    unviewable: vec![],
                    earlier: vec![],
                    quote: None,
                },
                ..halt
            },
            Self::Halt => halt,
            Self::ChildHalt => halt.passed_down(session(CHILD)),
            Self::Fork(number) => Event {
                id: id(60 + u32::try_from(number).unwrap()),
                source: EventSource::FormerHolder(node(0)),
                body: EventBody::Fork(ForkNotice {
                    text: "You went on.".into(),
                    by_children: false,
                    record: ForkRecord {
                        items: ContentHash::of(b"items"),
                        named: vec![],
                    },
                }),
                ..halt
            },
        }
    }

    /// The input that `event` is.
    fn of(event: &Event) -> Self {
        let inputs = [Self::Message, Self::Halt, Self::ChildHalt];
        let same = |input: &Self| input.event().id == event.id;
        inputs.into_iter().find(same).unwrap()
    }
}

fn main() -> SessionRef {
    SessionRef {
        id: session(MAIN),
        name: "main".parse().unwrap(),
    }
}

fn node(index: usize) -> NodeRef {
    NodeRef {
        id: id(NODES[index]),
        name: format!("node-{index}").parse().unwrap(),
    }
}

fn change_id(roam: usize) -> CommandId {
    id(50 + u32::try_from(roam).unwrap())
}

impl Message {
    fn command(self) -> Command {
        match self {
            Self::Change { roam, held, to } => Command {
                id: change_id(roam),
                body: CommandBody::ChangeHolder {
                    root: session(MAIN),
                    held: Epoch(held),
                    to: node(to).id,
                    cause: HolderChangeCause::Roam { by: None },
                },
            },
            Self::TakeOver { number, held, to } => Command {
                id: id(70 + u32::try_from(number).unwrap()),
                body: CommandBody::ChangeHolder {
                    root: session(MAIN),
                    held: Epoch(held),
                    to: node(to).id,
                    cause: HolderChangeCause::Takeover {
                        by: TakeoverBy::Owner,
                    },
                },
            },
            Self::Withdraw { roam } => Command {
                id: change_id(roam),
                body: CommandBody::Withdraw,
            },
        }
    }
}

impl Fact {
    /// Whether a Session of the tree is to know of it, wherever it goes on.
    fn matters(self) -> bool {
        match self {
            Self::Took(_) | Self::Worked | Self::Asked { .. } => true,
            Self::RoamStarted { .. } | Self::RoamFailed { .. } | Self::HolderChanged => false,
        }
    }

    /// What the root's Log holds of it; none for what the child did.
    fn root_entry(self, by: usize) -> Option<EntryBody> {
        let working_dir = || WorkingDir::new(node(by).id, "/work".into()).unwrap();
        Some(match self {
            Self::Worked | Self::Took(Input::ChildHalt) => return None,
            // The Round that takes an input starts with it.
            Self::Took(Input::Message | Input::Fork(_)) => EntryBody::RoundStarted {
                run: id::<RunId>(1),
                round: id::<RoundId>(1),
                safe_mode: false,
                working_dir: working_dir(),
            },
            Self::Took(input @ (Input::Halt | Input::GoBack)) => EntryBody::EventConsumed {
                event: input.event(),
            },
            Self::Asked { to } => EntryBody::EventConsumed {
                event: Event {
                    id: id::<EventId>(3),
                    body: EventBody::Roam { to: node(to) },
                    ..Input::Halt.event()
                },
            },
            Self::RoamStarted { to, roam } => EntryBody::RoamStarted {
                to: node(to),
                by: None,
                command: change_id(roam),
            },
            Self::RoamFailed { to } => EntryBody::RoamFailed {
                from: node(by),
                to: node(to),
                by: None,
                failure: RoamFailure::CopyIncomplete,
            },
            Self::HolderChanged => EntryBody::HolderChanged {
                from: node(by),
                to: node(by),
                cause: ArrivalCause::Roam { by: None },
                working_dir: working_dir(),
            },
        })
    }
}

impl Node {
    /// Whether it accepted `input` before: it waits here, or the tree shows it taken.
    fn has(&self, input: Input) -> bool {
        self.inbox.contains(&input) || self.took(input)
    }

    fn took(&self, input: Input) -> bool {
        self.tree
            .iter()
            .any(|commit| commit.fact == Fact::Took(input))
    }

    /// The Sessions with what waits for them, as alignment reads them.
    fn sessions(&self) -> NodeSessions {
        let entry = |number: u32| {
            let waiting = self.inbox.iter().map(|input| input.event());
            let halts = waiting.filter(|event| {
                event.session == session(number) && matches!(event.body, EventBody::Halt(_))
            });
            let entry = NodeSession {
                root: session(MAIN),
                parent: (number == CHILD).then(|| session(MAIN)),
                archived_with_child: None,
                log_ended: false,
                waiting_halts: halts.collect(),
            };
            (session(number), entry)
        };
        [MAIN, CHILD].map(entry).into_iter().collect()
    }

    /// The Inbox's one write function: an input once, and a halt of the tree passed down where the
    /// tree is held.
    fn accept(&mut self, input: Input, holds: bool) {
        if self.has(input) {
            return;
        }
        self.inbox.insert(input);
        let event = input.event();
        if holds && event.halts_subtree() {
            for halt in self.sessions().passed_down(&event) {
                self.accept(Input::of(&halt), holds);
            }
        }
    }

    fn commit(&mut self, commit: Commit) {
        if let Fact::Took(input) = commit.fact {
            self.inbox.remove(&input);
        }
        self.tree.push(commit);
    }

    /// The roam that the root is to carry out, by its Log: where to, and its number once the change
    /// of holder may have been handed over.
    fn roam(&self, here: usize) -> Option<(usize, Option<usize>)> {
        let entries: Vec<_> = (1..)
            .zip(&self.tree)
            .filter_map(|(seq, commit)| {
                Some(Entry {
                    pos: LogPos {
                        epoch: Epoch(commit.epoch),
                        seq: Seq(seq),
                    },
                    at: at(0),
                    body: commit.fact.root_entry(commit.by)?,
                })
            })
            .collect();
        let roam = unsettled_roam(&entries, &main(), node(here).id)?;
        let to = (0..NODES.len()).find(|index| node(*index).id == roam.to.id);
        let number = |command| (0..).find(|number| change_id(*number) == command);
        Some((to.unwrap(), roam.command.and_then(number)))
    }

    /// The hold the tree was last written in.
    fn written_in(&self) -> u64 {
        self.tree.last().map_or(1, |last| last.epoch)
    }

    /// Where its commits to the tree stand, in order.
    fn line(&self) -> impl DoubleEndedIterator<Item = (CommitPos, Commit)> {
        let numbered = self.tree.iter().enumerate();
        numbered.map(|(index, commit)| (pos(index, *commit), *commit))
    }

    fn end(&self) -> Option<CommitPos> {
        self.line().next_back().map(|(pos, _)| pos)
    }

    /// Whether it has the commit at `pos`; there is always one before the first.
    fn goes_through(&self, pos: Option<CommitPos>) -> bool {
        pos.is_none_or(|pos| self.line().any(|(own, _)| own == pos))
    }

    /// The commit it tells of to a node that has the tree up to `after` and knows of its holds
    /// through `hold`.
    fn tells(&self, after: Option<CommitPos>, hold: u64) -> Option<(Told, Commit)> {
        let mut line = self.line().filter(|(pos, _)| pos.epoch <= Epoch(hold));
        let (pos, commit) = line.find(|(pos, _)| Some(*pos) > after)?;
        let before = self.line().take_while(|(before, _)| *before < pos);
        let previous = before.last().map(|(before, _)| before);
        Some((Told { pos, previous }, commit))
    }
}

/// Where the commit that has `index` others before it stands.
fn pos(index: usize, commit: Commit) -> CommitPos {
    CommitPos {
        epoch: Epoch(commit.epoch),
        number: index as u64 + 1,
    }
}

impl Space {
    fn new(nodes: usize, inputs: &[Input], [roams, crashes, longest_log]: [usize; 3]) -> Self {
        let mut founded = Control::default();
        let listed = CommandBody::CreateRoot {
            root: root(MAIN, "main", node(0).id),
            if_taken: IfTaken::Reuse,
        };
        let commands = [
            found(1),
            join(2, member(NODES[1], "vps"), &[], &NODES[..2]),
            join(3, member(NODES[2], "homelab"), &[], &NODES),
            command(4, listed),
        ];
        founded.apply(&commands, &BTreeSet::new()).unwrap();
        Self {
            founded,
            applied: RwLock::default(),
            nodes,
            inputs: inputs.to_vec(),
            roams,
            takeovers: 0,
            crashes,
            longest_log,
            child_rounds: 1,
            reachable: Vec::new(),
        }
    }

    /// The control plane of a node that applied the commands of `log`.
    fn applied(&self, log: &[Message]) -> Arc<Applied> {
        if let Some(applied) = self.applied.read().unwrap().get(log) {
            return applied.clone();
        }
        let mut control = self.founded.clone();
        let commands: Vec<_> = log.iter().map(|message| message.command()).collect();
        let newly = control.apply(&commands, &BTreeSet::new()).unwrap();
        let decisions = newly
            .into_iter()
            .map(|(command, decision, _)| (command, decision));
        let applied = Arc::new(Applied {
            record: control.root(session(MAIN)).unwrap().clone(),
            decisions: decisions.collect(),
            control,
        });
        let mut known = self.applied.write().unwrap();
        known.insert(log.to_vec(), applied.clone());
        applied
    }

    /// The control plane of the node `index`.
    fn control_plane(&self, world: &World, index: usize) -> Arc<Applied> {
        self.applied(&world.log[..world.nodes[index].applied])
    }

    /// The node that `index` takes to hold the tree, and which hold that is.
    fn holder(&self, world: &World, index: usize) -> (usize, u64) {
        self.control_plane(world, index).holder()
    }

    /// What the node `index` does with the commit that `there` tells it comes next; none when there
    /// is none.
    fn step(&self, world: &World, index: usize, there: usize) -> Option<(FollowStep, Commit)> {
        let this = &world.nodes[index];
        let binding = self.control_plane(world, index).record.binding();
        let last = this.end();
        let (told, commit) = world.nodes[there].tells(last, binding.epoch.0)?;
        let mut line = this.line().map(|(pos, _)| pos).rev();
        let shared = line.find(|pos| Some(*pos) <= told.previous);
        Some((follow(node(index).id, binding, last, shared, told), commit))
    }

    /// Have the node `index` take what `there` tells it comes next, and cut what is no part of the
    /// tree's line: what it did itself it tells the tree of, once.
    fn take_next(&self, world: &mut World, index: usize, there: usize) -> bool {
        let Some((FollowStep::GoOn { kept, is_next }, commit)) = self.step(world, index, there)
        else {
            return false;
        };
        let this = &mut world.nodes[index];
        let line: Vec<_> = this.line().collect();
        let stays = line.partition_point(|(pos, _)| Some(*pos) <= kept);
        this.tree.truncate(stays);
        if !this.goes_through(world.back_to) {
            this.inbox.remove(&Input::GoBack);
        }
        let mut own = line[stays..].to_vec();
        own.retain(|(_, commit)| commit.by == index && commit.fact.matters());
        if !own.is_empty() {
            this.accept(Input::Fork(world.forks.len()), false);
            world.forks.push(own);
        }
        if is_next {
            this.commit(commit);
        }
        stays < line.len() || is_next
    }

    /// What the holder `index`, in the hold `epoch`, may do now.
    fn acts(&self, world: &World, index: usize, epoch: u64, acts: &mut Vec<Act>) {
        let this = &world.nodes[index];
        let Memory {
            state,
            child_works,
            handed_over,
        } = this.memory;
        if this.written_in() < epoch {
            acts.push(Act::HolderChanged);
            return;
        }
        let worked = this.tree.iter().filter(|c| c.fact == Fact::Worked).count();
        if child_works {
            acts.push(Act::ChildFinishes);
        } else if state != TreeState::Paused && this.inbox.contains(&Input::ChildHalt) {
            acts.push(Act::Take(Input::ChildHalt));
        } else if state == TreeState::Going
            && worked < self.child_rounds
            && !this.took(Input::ChildHalt)
        {
            acts.push(Act::ChildStarts);
        }
        let halted = this.inbox.contains(&Input::Halt);
        let roam = this.roam(index);
        match (state, roam) {
            // A halt comes before everything else at a boundary.
            (TreeState::Going, _) if halted => acts.push(Act::Take(Input::Halt)),
            (TreeState::Going, Some(_)) => acts.push(Act::Pause),
            (TreeState::Going, None) => {
                let next = this
                    .inbox
                    .iter()
                    .find(|input| matches!(input, Input::Message | Input::GoBack | Input::Fork(_)));
                acts.extend(next.map(|input| Act::Take(*input)));
                let asked = |c: &&Commit| matches!(c.fact, Fact::Asked { .. });
                if this.tree.iter().filter(asked).count() < self.roams {
                    let others = (0..self.nodes).filter(|to| *to != index);
                    acts.extend(others.map(Act::Ask));
                }
            }
            (TreeState::Pausing, _) => {
                if !child_works {
                    acts.push(Act::Start);
                }
                if halted {
                    acts.push(Act::GiveUp);
                }
            }
            (TreeState::Paused, Some((to, _))) if !handed_over => {
                acts.push(Act::GiveUp);
                let there = &world.nodes[to];
                if there.tree.len() == this.tree.len()
                    && this.inbox.iter().all(|input| there.has(*input))
                {
                    acts.push(Act::ChangeHolder);
                }
            }
            (TreeState::Paused, Some((_, Some(roam)))) => {
                let applied = self.control_plane(world, index);
                if applied.decisions.contains_key(&change_id(roam)) {
                    acts.push(Act::Stay);
                } else if !world.sent.contains(&Message::Withdraw { roam }) {
                    acts.push(Act::Withdraw);
                }
            }
            (TreeState::Paused, Some((_, None)) | None) => {
                panic!("a tree pauses only as its root writes that it leaves")
            }
        }
    }

    /// Have the holder `index`, in the hold `epoch`, do `act`.
    fn act(&self, world: &mut World, index: usize, epoch: u64, act: Act) {
        let roam = world.nodes[index].roam(index);
        let this = &mut world.nodes[index];
        let done = &mut world.done;
        let mut commit = |this: &mut Node, fact: Fact| {
            let commit = Commit {
                epoch,
                by: index,
                fact,
            };
            if fact.matters() {
                done.insert((pos(this.tree.len(), commit), index));
            }
            this.commit(commit);
        };
        match act {
            Act::HolderChanged => commit(this, Fact::HolderChanged),
            Act::ChildStarts => this.memory.child_works = true,
            Act::ChildFinishes => {
                this.memory.child_works = false;
                commit(this, Fact::Worked);
            }
            Act::Take(input) => commit(this, Fact::Took(input)),
            Act::Ask(to) => commit(this, Fact::Asked { to }),
            Act::Pause => this.memory.state = TreeState::Pausing,
            Act::Start => {
                this.memory.state = TreeState::Paused;
                let (to, _) = roam.unwrap();
                let roam = world.asked[0];
                commit(this, Fact::RoamStarted { to, roam });
                world.asked[0] += 1;
            }
            Act::ChangeHolder => {
                this.memory.handed_over = true;
                let (to, number) = roam.unwrap();
                world.sent.insert(Message::Change {
                    roam: number.unwrap(),
                    held: epoch,
                    to,
                });
            }
            Act::GiveUp => {
                this.memory.state = TreeState::Going;
                // A halt that waits supersedes the roam as the root takes it.
                if !this.inbox.contains(&Input::Halt) {
                    let (to, _) = roam.unwrap();
                    commit(this, Fact::RoamFailed { to });
                }
            }
            Act::Withdraw => {
                let (_, number) = roam.unwrap();
                world.sent.insert(Message::Withdraw {
                    roam: number.unwrap(),
                });
            }
            Act::Stay => {
                this.memory = Memory::default();
                let (to, _) = roam.unwrap();
                commit(this, Fact::RoamFailed { to });
            }
        }
    }

    /// Start `index` again from what its database holds: a tree whose root may have handed over the
    /// change of holder stays paused.
    fn restart(&self, world: &mut World, index: usize) {
        let (holder, epoch) = self.holder(world, index);
        let this = &mut world.nodes[index];
        this.memory = Memory::default();
        if holder != index || this.written_in() < epoch {
            return;
        }
        match this.roam(index) {
            Some((_, Some(_))) => {
                this.memory.state = TreeState::Paused;
                this.memory.handed_over = true;
            }
            Some((to, None)) => this.commit(Commit {
                epoch,
                by: index,
                fact: Fact::RoamFailed { to },
            }),
            None => {}
        }
    }
}

impl Model for Space {
    type State = World;
    type Action = Step;

    fn init_states(&self) -> Vec<World> {
        vec![World {
            log: Vec::new(),
            sent: BTreeSet::new(),
            nodes: Default::default(),
            accepted: BTreeSet::new(),
            back_to: None,
            asked: [0; 2],
            forks: Vec::new(),
            done: BTreeSet::new(),
            crashes: 0,
        }]
    }

    fn actions(&self, world: &World, steps: &mut Vec<Step>) {
        if world.log.len() < self.longest_log {
            steps.extend(world.sent.iter().copied().map(Step::Arrive));
        }
        for (index, this) in world.nodes.iter().enumerate().take(self.nodes) {
            if this.applied < world.log.len() {
                steps.push(Step::Apply(index));
            }
            let mut inputs = self.inputs.iter();
            let sent = inputs.find(|input| !world.accepted.contains(input));
            steps.extend(sent.map(|input| Step::Accept(index, *input)));
            let (holder, epoch) = self.holder(world, index);
            if holder == index {
                let mut acts = Vec::new();
                self.acts(world, index, epoch, &mut acts);
                steps.extend(acts.into_iter().map(|act| Step::Act(index, act)));
                if world.crashes < self.crashes {
                    steps.push(Step::Crash(index));
                }
            } else {
                let there = &world.nodes[holder];
                if self.step(world, index, holder).is_some() {
                    steps.push(Step::Follow(index));
                } else if there.end() == this.end()
                    && there.inbox.iter().any(|input| !this.has(*input))
                {
                    steps.push(Step::TakeInputs(index));
                }
                if there.goes_through(this.end())
                    && this.inbox.iter().any(|input| !there.has(*input))
                {
                    steps.push(Step::HandOver(index));
                }
                if world.asked[1] < self.takeovers {
                    let others = (0..self.nodes).filter(|with| *with != index && *with != holder);
                    let with = others.map(Some).chain([None]);
                    steps.extend(with.map(|with| Step::TakeOver { by: index, with }));
                }
            }
        }
    }

    fn next_state(&self, world: &World, step: Step) -> Option<World> {
        let mut world = world.clone();
        match step {
            Step::Arrive(message) => world.log.push(message),
            Step::Apply(index) => {
                let (before, _) = self.holder(&world, index);
                world.nodes[index].applied += 1;
                let applied = self.control_plane(&world, index);
                let this = &mut world.nodes[index];
                let given = align(&applied.control, node(index).id, &this.sessions()).halts;
                let (holder, _) = applied.holder();
                for halt in given {
                    this.accept(Input::of(&halt), holder == index);
                }
                if holder != before {
                    this.memory = Memory::default();
                }
            }
            Step::Follow(index) => {
                let (holder, _) = self.holder(&world, index);
                self.take_next(&mut world, index, holder);
            }
            Step::TakeInputs(index) => {
                let (holder, _) = self.holder(&world, index);
                for input in world.nodes[holder].inbox.clone() {
                    world.nodes[index].accept(input, false);
                }
            }
            Step::TakeOver { by, with } => {
                while with.is_some_and(|with| self.take_next(&mut world, by, with)) {}
                let (_, held) = self.holder(&world, by);
                world.sent.insert(Message::TakeOver {
                    number: world.asked[1],
                    held,
                    to: by,
                });
                world.asked[1] += 1;
            }
            Step::Accept(index, input) => {
                let (holder, _) = self.holder(&world, index);
                world.accepted.insert(input);
                if input == Input::GoBack {
                    world.back_to = world.nodes[index].end();
                }
                world.nodes[index].accept(input, holder == index);
            }
            Step::HandOver(index) => {
                let (holder, _) = self.holder(&world, index);
                let (there, _) = self.holder(&world, holder);
                for input in world.nodes[index].inbox.clone() {
                    world.nodes[holder].accept(input, there == holder);
                }
            }
            Step::Crash(index) => {
                world.crashes += 1;
                self.restart(&mut world, index);
            }
            Step::Act(index, act) => {
                let (_, epoch) = self.holder(&world, index);
                self.act(&mut world, index, epoch, act);
            }
        }
        Some(world)
    }

    fn properties(&self) -> Vec<Property<Self>> {
        let always = promises::ALWAYS
            .into_iter()
            .map(|(name, holds)| Property::always(name, holds));
        let reachable = self.reachable.iter();
        always
            .chain(reachable.map(|(name, reached)| Property::sometimes(name, *reached)))
            .collect()
    }
}
