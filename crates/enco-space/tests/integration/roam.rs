//! A tree goes between three nodes while its owner speaks to it and halts it from any of them.
//! Commands to the control plane are lost, repeated and late, and a node crashes. Stateright visits
//! every reachable state and checks in each that at most one node goes on with the tree, and that
//! nothing accepted for it is lost or taken twice.
//!
//! What a node decides from its Log and the control plane it asks the functions that a store and an
//! actor ask. How an actor pauses its tree, and what it does step by step, is modelled here.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "test helpers fail by panicking"
)]
use crate::support::*;
use enco_core::{
    CommandId, Entry, EntryBody, Epoch, Event, EventBody, EventId, EventSource, Halt,
    HolderChangeCause, IfTaken, LogPos, NodeId, NodeRef, RoamFailure, RoundId, RunId, Seq,
    SessionRef, WorkingDir, unsettled_roam,
};
use enco_space::{
    Command, CommandBody, Control, Decision, NodeSession, NodeSessions, RootRecord, align,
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
    crashes: usize,
    longest_log: usize,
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
    crashes: usize,
}

/// A command about the tree, with the number of the roam it is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Message {
    Change { roam: usize, held: u64, to: usize },
    Withdraw { roam: usize },
}

/// An input for a Session of the tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Input {
    /// The owner's message for the root.
    Message,
    /// The owner's halt of the whole tree.
    Halt,
    /// That halt, as the child is given it.
    ChildHalt,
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
    /// A Session took an input; the owner's message starts a Round.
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
    /// A node accepts an input from the owner.
    Accept(usize, Input),
    /// A node hands the inputs that wait to the one it takes to hold the tree.
    HandOver(usize),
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
    /// A Session takes an input: the owner's message in a Round, a halt between two.
    Take(Input),
    /// The root is asked to go to another node, or decides to.
    Ask(usize),
    /// The root begins to leave.
    Pause,
    /// Nothing is done in the tree any more: it pauses, and the root writes that it leaves.
    Start,
    /// The root hands the inputs that wait to the other node, which has every commit.
    BringInputs,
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

fn cause() -> HolderChangeCause {
    HolderChangeCause::Roam { by: None }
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
                    cause: cause(),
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
    /// What the root's Log holds of it; none for what the child did.
    fn root_entry(self, by: usize) -> Option<EntryBody> {
        let working_dir = || WorkingDir::new(node(by).id, "/work".into()).unwrap();
        Some(match self {
            Self::Worked | Self::Took(Input::ChildHalt) => return None,
            // The Round that takes the message starts with it.
            Self::Took(Input::Message) => EntryBody::RoundStarted {
                run: id::<RunId>(1),
                round: id::<RoundId>(1),
                safe_mode: false,
                working_dir: working_dir(),
            },
            Self::Took(input) => EntryBody::EventConsumed {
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
                cause: cause(),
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
            crashes,
            longest_log,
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
        } else if state == TreeState::Going && worked < 1 && !this.took(Input::ChildHalt) {
            acts.push(Act::ChildStarts);
        }
        let halted = this.inbox.contains(&Input::Halt);
        let roam = this.roam(index);
        match (state, roam) {
            // A halt comes before everything else at a boundary.
            (TreeState::Going, _) if halted => acts.push(Act::Take(Input::Halt)),
            (TreeState::Going, Some(_)) => acts.push(Act::Pause),
            (TreeState::Going, None) => {
                if this.inbox.contains(&Input::Message) {
                    acts.push(Act::Take(Input::Message));
                }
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
                if there.tree.len() == this.tree.len() {
                    if this.inbox.iter().all(|input| there.has(*input)) {
                        acts.push(Act::ChangeHolder);
                    } else {
                        acts.push(Act::BringInputs);
                    }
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
        let commit = |this: &mut Node, fact| {
            this.commit(Commit {
                epoch,
                by: index,
                fact,
            });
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
                let started = |c: &&Commit| matches!(c.fact, Fact::RoamStarted { .. });
                let number = this.tree.iter().filter(started).count();
                this.memory.state = TreeState::Paused;
                let (to, _) = roam.unwrap();
                commit(this, Fact::RoamStarted { to, roam: number });
            }
            Act::BringInputs => {
                let inputs = this.inbox.clone();
                let (to, _) = roam.unwrap();
                for input in inputs {
                    world.nodes[to].accept(input, false);
                }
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
                if this.tree.len() < there.tree.len() {
                    steps.push(Step::Follow(index));
                }
                if this.inbox.iter().any(|input| !there.has(*input)) {
                    steps.push(Step::HandOver(index));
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
                let next = world.nodes[holder].tree[world.nodes[index].tree.len()];
                world.nodes[index].commit(next);
            }
            Step::Accept(index, input) => {
                let (holder, _) = self.holder(&world, index);
                world.accepted.insert(input);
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
        let always: [(&'static str, Predicate); 7] = [
            ("at most one node goes on with the tree", one_goes_on),
            ("its holder alone writes a hold", written_by_holder),
            ("of two copies one begins the other", one_line),
            ("an input is taken once", taken_once),
            ("an accepted input waits or was taken", nothing_lost),
            ("a halt of the tree reaches every Session", halted_whole),
            ("only a change that was accepted is recorded", as_decided),
        ];
        let always = always
            .into_iter()
            .map(|(name, holds)| Property::always(name, holds));
        let reachable = self.reachable.iter();
        always
            .chain(reachable.map(|(name, reached)| Property::sometimes(name, *reached)))
            .collect()
    }
}

/// The copy of the tree that goes furthest.
fn longest(world: &World) -> &[Commit] {
    let trees = world.nodes.iter().map(|node| node.tree.as_slice());
    trees.max_by_key(|tree| tree.len()).unwrap()
}

/// A node goes on with the tree when it takes itself to hold it and has not paused it.
fn one_goes_on(space: &Space, world: &World) -> bool {
    let going = (0..NODES.len()).filter(|index| {
        let (holder, _) = space.holder(world, *index);
        holder == *index && world.nodes[*index].memory.state != TreeState::Paused
    });
    going.count() <= 1
}

fn written_by_holder(space: &Space, world: &World) -> bool {
    let applied = space.applied(&world.log);
    longest(world).iter().all(|commit| {
        applied.record.holder_in(Epoch(commit.epoch)) == Some::<NodeId>(node(commit.by).id)
    })
}

fn one_line(_: &Space, world: &World) -> bool {
    let longest = longest(world);
    let mut nodes = world.nodes.iter();
    nodes.all(|node| longest.starts_with(&node.tree))
}

fn taken_once(_: &Space, world: &World) -> bool {
    let inputs = [Input::Message, Input::Halt, Input::ChildHalt];
    inputs.iter().all(|input| {
        let taken = |commit: &&Commit| commit.fact == Fact::Took(*input);
        longest(world).iter().filter(taken).count() <= 1
    })
}

fn nothing_lost(_: &Space, world: &World) -> bool {
    let mut accepted = world.accepted.iter();
    accepted.all(|input| world.nodes.iter().any(|node| node.has(*input)))
}

/// Wherever the tree is held and a halt of it is, the child has its own.
fn halted_whole(space: &Space, world: &World) -> bool {
    (0..NODES.len()).all(|index| {
        let (holder, _) = space.holder(world, index);
        let this = &world.nodes[index];
        holder != index || !this.has(Input::Halt) || this.has(Input::ChildHalt)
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
    longest(world)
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
    let since = longest(world)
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
