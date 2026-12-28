//! Two nodes of a Space ask it to confirm them, are recorded as absent and as back, and take a tree
//! over from one that is away for too long. Questions and commands are late or lost, a node starts
//! again, declares how long it is there or is removed, and no two clocks agree. Stateright visits
//! every reachable state and checks in each that whoever goes on with the tree is the one that the
//! control plane has hold it.
//!
//! The control plane is one line of commands, of which a node has applied a beginning. Who orders
//! them is no matter here, and changes as it likes: all a node gets of it is how far the line went
//! at some moment after it asked, which is what a read that a majority confirms comes to. That a
//! node is away is noticed at any time, rightly or not.
#![expect(clippy::unwrap_used, reason = "test helpers fail by panicking")]
use crate::support::*;
use enco_core::{AbsenceId, Epoch, HolderChangeCause, IfTaken, NodeId, TakeoverBy, Uptime};
use enco_space::{Absences, Command, CommandBody, Control, Lease, Moment, Term};
use stateright::{Checker, Model, Property};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, RwLock},
    time::Duration,
};

const MAIN: u32 = 10;
/// The nodes, by number; the first created the root.
const NODES: [u32; 2] = [100, 101];
const SECOND: Duration = Duration::from_secs(1);
/// What every clock says now: only how long ago something was matters, so a second goes by as what
/// a node remembers moves back.
const NOW: Moment = Moment(Duration::from_secs(100));

/// What the checker may do at most.
struct Space {
    founded: Control,
    /// What the control plane comes to after each line of commands.
    applied: RwLock<BTreeMap<Vec<Message>, Arc<Control>>>,
    longest_log: usize,
    /// How far two clocks are ever apart: a second, or not at all.
    drift: Duration,
    /// The nodes that are noticed to be away, in this order.
    absences: Vec<usize>,
    /// How often some node may do or suffer each of these.
    declarations: usize,
    restarts: usize,
    roams: usize,
    removals: usize,
    /// What some reachable state must show, so that the promise is not kept vacuously.
    reachable: Vec<(&'static str, Predicate)>,
}

type Predicate = fn(&Space, &World) -> bool;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct World {
    /// The agreed order of the commands.
    log: Vec<Message>,
    /// The commands on their way to it, each of which may arrive late or never.
    sent: BTreeSet<Message>,
    nodes: [Node; 2],
    restarts: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Message {
    Absent {
        node: usize,
    },
    Back {
        node: usize,
        number: u64,
    },
    /// What the owner has a node declare, which is its declaration `number`.
    Declare {
        node: usize,
        number: usize,
        uptime: Declared,
    },
    /// The first node withdraws its declaration `number`.
    Withdraw {
        number: usize,
    },
    Remove {
        node: usize,
    },
    Roam {
        held: u64,
        to: usize,
    },
    TakeOver {
        held: u64,
        to: usize,
        absence: (usize, u64),
    },
}

/// An [`Uptime`] that has an order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Declared {
    AlwaysOn,
    OftenOffline,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
struct Node {
    /// How much of the log it has applied.
    applied: usize,
    /// Whether its clock is ahead of the slowest.
    ahead: bool,
    lease: Lease,
    absences: Absences,
    /// What it asked the control plane: when, and how far the line went as that was read.
    asked: Option<(Moment, Option<usize>)>,
    /// What it declares of itself, by the number of the declaration, which its database has until
    /// the node reads what came of that.
    declares: Option<(usize, Declared)>,
    /// Whether it handed over a change of holder, and does nothing more in the tree.
    paused: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Step {
    /// A second goes by for a node, or for every one while no clock is ahead of another, whether
    /// they do anything or sleep.
    Tick(Option<usize>),
    /// The control plane takes a command that was sent.
    Arrive(Message),
    /// Whoever orders the commands notices that a node is away, or thinks so.
    Notice(usize),
    /// The owner has the first node removed.
    Remove,
    Apply(usize),
    /// A node asks the control plane to confirm it.
    Ask(usize),
    /// A majority confirms how far the line goes now.
    Read(usize),
    /// The node has applied as far as that.
    Confirm(usize),
    /// A node that reads that it is absent says that it is back.
    Return(usize),
    /// The owner has the first node declare this.
    Declare(Declared),
    /// The owner has it declare something again before it knows what came of the last.
    Withdraw,
    /// The node that goes on with the tree hands it over to the other.
    Roam(usize),
    TakeOver(usize),
    Restart(usize),
}

fn node(index: usize) -> NodeId {
    id(NODES[index])
}

impl Declared {
    fn uptime(self) -> Uptime {
        match self {
            Self::AlwaysOn => Uptime::AlwaysOn,
            Self::OftenOffline => Uptime::OftenOffline,
        }
    }

    /// The term by the model's short clocks. The others wait as much longer as two clocks come
    /// apart at both ends of the wait, when they are `drift` apart.
    fn term(self, drift: Duration) -> Term {
        let goes_on = match self {
            Self::AlwaysOn => 2 * SECOND,
            Self::OftenOffline => SECOND,
        };
        Term {
            goes_on,
            waited: goes_on + 2 * drift,
        }
    }
}

impl Message {
    /// The command as it is `at` that place in the line. A withdrawal has the identity of the
    /// declaration it withdraws, so whichever comes first decides.
    fn command(self, at: u32) -> Command {
        let number = match self {
            Self::Declare { number, .. } | Self::Withdraw { number } => {
                1000 + u32::try_from(number).unwrap()
            }
            _ => at,
        };
        command(number, self.body())
    }

    fn body(self) -> CommandBody {
        let change = |held, to, cause| CommandBody::ChangeHolder {
            root: session(MAIN),
            held: Epoch(held),
            to: node(to),
            cause,
        };
        let absence = |(index, number)| AbsenceId {
            node: node(index),
            number,
        };
        match self {
            Self::Absent { node: index } => CommandBody::BeginAbsence {
                node: node(index),
                since: at(0),
            },
            Self::Back {
                node: index,
                number,
            } => CommandBody::EndAbsence {
                absence: absence((index, number)),
                at: at(0),
            },
            Self::Declare { node, uptime, .. } => {
                let uptime = Some(uptime.uptime());
                update_member(1, NODES[node], None, Default::default(), uptime).body
            }
            Self::Withdraw { .. } => CommandBody::Withdraw,
            Self::Remove { node } => remove_member(1, NODES[node], &[], &[]).body,
            Self::Roam { held, to } => change(held, to, HolderChangeCause::Roam { by: None }),
            Self::TakeOver {
                held,
                to,
                absence: by,
            } => {
                let by = TakeoverBy::Absence {
                    absence: absence(by),
                };
                change(held, to, HolderChangeCause::Takeover { by })
            }
        }
    }
}

/// The control plane as a node reads it.
trait Read {
    /// The node that holds the tree, and in which hold.
    fn holder(&self) -> (usize, u64);
    fn absent(&self, index: usize) -> Option<AbsenceId>;
    fn declared(&self, index: usize) -> Declared;
}

impl Read for Control {
    fn holder(&self) -> (usize, u64) {
        let binding = self.root(session(MAIN)).unwrap().binding();
        let index = (0..NODES.len()).find(|index| node(*index) == binding.node);
        (index.unwrap(), binding.epoch.0)
    }

    fn absent(&self, index: usize) -> Option<AbsenceId> {
        self.member_record(node(index)).unwrap().absent()
    }

    fn declared(&self, index: usize) -> Declared {
        let member = &self.member_record(node(index)).unwrap().member;
        match member.as_full().unwrap().uptime {
            Uptime::AlwaysOn => Declared::AlwaysOn,
            Uptime::OftenOffline => Declared::OftenOffline,
        }
    }
}

impl Node {
    /// Move what the node remembers back by a second. What is so long ago that it makes no
    /// difference any more stays as long ago, or is forgotten.
    fn grow_older(&mut self, open: Vec<AbsenceId>, longest: Term) {
        let older = |moment: Moment| Moment(moment.0 - SECOND);
        let counts = |asked: &Moment| NOW < asked.plus(longest.goes_on);
        let renewed = self.lease.renewed().map(older).filter(counts);
        self.lease = Lease::default();
        if let Some(asked) = renewed {
            self.lease.renew(asked);
        }
        let asked = self.asked.map(|(asked, read)| (older(asked), read));
        self.asked = asked.filter(|(asked, _)| counts(asked));
        let at_once = Term {
            goes_on: Duration::ZERO,
            waited: Duration::ZERO,
        };
        let before = std::mem::take(&mut self.absences);
        let mut known = Vec::new();
        for absence in open {
            let learned = before.runs_out(absence, at_once).unwrap();
            known.push(absence);
            let learned = older(learned).max(Moment(NOW.0 - longest.waited));
            self.absences.learn(known.iter().copied(), learned);
        }
    }
}

impl Space {
    /// Nodes that are there as `uptime` says; the first holds the tree and has no vote.
    fn new(uptime: Declared, longest_log: usize) -> Self {
        let mut founded = Control::default();
        let listed = CommandBody::CreateRoot {
            root: root(MAIN, "main", node(0)),
            if_taken: IfTaken::Reuse,
        };
        let declare = |node| {
            let number = 0;
            Message::Declare {
                node,
                number,
                uptime,
            }
        };
        let commands = [
            found(1),
            join(2, member(NODES[1], "vps"), &[], &NODES),
            set_voters(3, &NODES[1..]),
            command(4, declare(0).body()),
            command(5, declare(1).body()),
            command(6, listed),
        ];
        founded.apply(&commands, &BTreeSet::new()).unwrap();
        Self {
            founded,
            applied: RwLock::default(),
            longest_log,
            drift: Duration::ZERO,
            absences: vec![0],
            declarations: 0,
            restarts: 0,
            roams: 0,
            removals: 0,
            reachable: Vec::new(),
        }
    }

    fn control(&self, log: &[Message]) -> Arc<Control> {
        if let Some(control) = self.applied.read().unwrap().get(log) {
            return control.clone();
        }
        let mut control = self.founded.clone();
        let numbered = (10..).zip(log);
        let commands: Vec<_> = numbered.map(|(at, message)| message.command(at)).collect();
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

    /// Whether the node `index` goes on with the tree now.
    fn goes_on(&self, world: &World, index: usize) -> bool {
        let (this, control) = (&world.nodes[index], self.seen(world, index));
        let declared = control.declared(index);
        let to_be = this.declares.map_or(declared, |(_, uptime)| uptime);
        let term = declared.term(self.drift).shorter(to_be.term(self.drift));
        control.holder().0 == index
            && !this.paused
            && this.lease.lasts(control.absent(index), term, NOW)
    }

    /// The takeover that the node `index` may ask for now; none while the tree is here, or the time
    /// of the node that holds it has not run out.
    fn takeover(&self, world: &World, index: usize) -> Option<Message> {
        let control = self.seen(world, index);
        let (holder, held) = control.holder();
        let absence = control.absent(holder).filter(|_| holder != index)?;
        let term = control.declared(holder).term(self.drift);
        let runs_out = world.nodes[index].absences.runs_out(absence, term)?;
        (runs_out <= NOW).then_some(Message::TakeOver {
            held,
            to: index,
            absence: (holder, absence.number),
        })
    }

    /// Have the node `index` learn which absences have not ended, by what it has applied.
    fn learn(&self, world: &mut World, index: usize) {
        let open = open_absences(&self.seen(world, index));
        world.nodes[index].absences.learn(open, NOW);
    }
}

fn open_absences(control: &Control) -> Vec<AbsenceId> {
    let records = control.member_records();
    records.filter_map(|record| record.absent()).collect()
}

impl World {
    /// How many commands were sent that `is_it` holds for.
    fn sent(&self, is_it: fn(&Message) -> bool) -> usize {
        let sent = self.log.iter().chain(&self.sent);
        sent.filter(|message| is_it(message)).count()
    }

    fn was_sent(&self, message: &Message) -> bool {
        self.log.contains(message) || self.sent.contains(message)
    }

    /// How often the first node declared something of itself.
    fn declarations(&self) -> usize {
        self.sent(|message| matches!(message, Message::Declare { .. }))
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
            restarts: 0,
        }]
    }

    fn actions(&self, world: &World, steps: &mut Vec<Step>) {
        let decided = self.control(&world.log);
        if world.log.len() < self.longest_log {
            steps.extend(world.sent.iter().copied().map(Step::Arrive));
            let noticed = world.sent(|message| matches!(message, Message::Absent { .. }));
            let next = self.absences.get(noticed);
            let there = next.filter(|index| decided.absent(**index).is_none());
            steps.extend(there.copied().map(Step::Notice));
            if world.sent(|message| matches!(message, Message::Remove { .. })) < self.removals {
                steps.push(Step::Remove);
            }
        }
        if world.declarations() < self.declarations {
            // One at a time: what came of the last is certain before the next.
            match world.nodes[0].declares {
                None => {
                    let either = [Declared::AlwaysOn, Declared::OftenOffline];
                    steps.extend(either.map(Step::Declare));
                }
                Some((number, _)) if !world.was_sent(&Message::Withdraw { number }) => {
                    steps.push(Step::Withdraw);
                }
                Some(_) => {}
            }
        }
        if self.drift.is_zero() {
            steps.push(Step::Tick(None));
        }
        for (index, this) in world.nodes.iter().enumerate() {
            let control = self.seen(world, index);
            if !self.drift.is_zero() && !this.ahead {
                steps.push(Step::Tick(Some(index)));
            }
            if this.applied < world.log.len() {
                steps.push(Step::Apply(index));
            }
            match this.asked {
                // Asked again at the same moment it would hear nothing else, and what a node that
                // does not hold the tree is confirmed in makes no difference here.
                None if control.holder().0 == index && this.lease.renewed() < Some(NOW) => {
                    steps.push(Step::Ask(index));
                }
                None => {}
                Some((_, None)) => steps.push(Step::Read(index)),
                Some((_, Some(read))) if read <= this.applied => steps.push(Step::Confirm(index)),
                Some(_) => {}
            }
            let record = control.member_record(node(index)).unwrap();
            if let Some(AbsenceId { number, .. }) = record.absent()
                && record.current().is_some()
                && !world.sent.contains(&Message::Back {
                    node: index,
                    number,
                })
            {
                steps.push(Step::Return(index));
            }
            if world.restarts < self.restarts {
                steps.push(Step::Restart(index));
            }
            if self.goes_on(world, index)
                && world.sent(|message| matches!(message, Message::Roam { .. })) < self.roams
            {
                steps.push(Step::Roam(index));
            }
            let takeover = self.takeover(world, index);
            if takeover.is_some_and(|takeover| !world.sent.contains(&takeover)) {
                steps.push(Step::TakeOver(index));
            }
        }
    }

    fn next_state(&self, world: &World, step: Step) -> Option<World> {
        let mut world = world.clone();
        match step {
            Step::Tick(whose) => {
                let longest = Declared::AlwaysOn.term(self.drift);
                for index in whose.map_or(0..NODES.len(), |index| index..index + 1) {
                    let open = open_absences(&self.seen(&world, index));
                    world.nodes[index].grow_older(open, longest);
                    world.nodes[index].ahead = true;
                }
                if world.nodes.iter().all(|node| node.ahead) {
                    world.nodes.iter_mut().for_each(|node| node.ahead = false);
                }
            }
            Step::Arrive(message) => {
                world.sent.remove(&message);
                world.log.push(message);
            }
            Step::Notice(node) => world.log.push(Message::Absent { node }),
            Step::Remove => world.log.push(Message::Remove { node: 0 }),
            Step::Apply(index) => {
                let before = self.seen(&world, index).holder();
                let message = world.log[world.nodes[index].applied];
                world.nodes[index].applied += 1;
                self.learn(&mut world, index);
                let now = self.seen(&world, index).holder();
                let this = &mut world.nodes[index];
                let decided = match message {
                    Message::Declare { number, .. } | Message::Withdraw { number } => Some(number),
                    _ => None,
                };
                this.declares = this.declares.filter(|(number, _)| decided != Some(*number));
                this.paused &= before == now;
            }
            Step::Ask(index) => world.nodes[index].asked = Some((NOW, None)),
            Step::Read(index) => {
                let (_, read) = world.nodes[index].asked.as_mut().unwrap();
                *read = Some(world.log.len());
            }
            Step::Confirm(index) => {
                let this = &mut world.nodes[index];
                let (asked, _) = this.asked.take().unwrap();
                this.lease.renew(asked);
            }
            Step::Return(index) => {
                let absence = self.seen(&world, index).absent(index).unwrap();
                world.sent.insert(Message::Back {
                    node: index,
                    number: absence.number,
                });
            }
            Step::Declare(uptime) => {
                let number = world.declarations();
                world.nodes[0].declares = Some((number, uptime));
                world.sent.insert(Message::Declare {
                    node: 0,
                    number,
                    uptime,
                });
            }
            Step::Withdraw => {
                let (number, _) = world.nodes[0].declares.unwrap();
                world.sent.insert(Message::Withdraw { number });
            }
            Step::Roam(from) => {
                let (_, held) = self.seen(&world, from).holder();
                world.nodes[from].paused = true;
                world.sent.insert(Message::Roam { held, to: 1 - from });
            }
            Step::TakeOver(to) => {
                world.sent.insert(self.takeover(&world, to).unwrap());
            }
            Step::Restart(index) => {
                world.restarts += 1;
                let this = &mut world.nodes[index];
                this.lease = Lease::default();
                this.absences = Absences::default();
                this.asked = None;
                self.learn(&mut world, index);
            }
        }
        Some(world)
    }

    fn properties(&self) -> Vec<Property<Self>> {
        let reachable = self.reachable.iter();
        [Property::always("only the holder goes on", holder_goes_on)]
            .into_iter()
            .chain(reachable.map(|(name, reached)| Property::sometimes(name, *reached)))
            .collect()
    }
}

/// Whoever goes on with the tree is the node that holds it by everything decided so far, also what
/// that node has not heard.
fn holder_goes_on(space: &Space, world: &World) -> bool {
    let (holder, _) = space.control(&world.log).holder();
    (0..NODES.len()).all(|index| index == holder || !space.goes_on(world, index))
}

fn check(space: Space) {
    let threads = std::thread::available_parallelism().map_or(1, Into::into);
    let checker = space.checker().threads(threads);
    checker.spawn_bfs().join().assert_properties();
}

/// The tree goes on at another node, which was confirmed after it took the tree over.
fn goes_on_elsewhere(space: &Space, world: &World) -> bool {
    space.goes_on(world, 1)
}

/// The first node was away and back, and goes on.
fn goes_on_after_all(space: &Space, world: &World) -> bool {
    let ended = |message: &Message| matches!(message, Message::Back { .. });
    world.log.iter().any(ended) && space.goes_on(world, 0)
}

/// A takeover came too late, for the holder was back.
fn came_too_late(space: &Space, world: &World) -> bool {
    let (_, held) = space.control(&world.log).holder();
    let takeover = |message: &Message| matches!(message, Message::TakeOver { .. });
    held == 1 && world.log.iter().any(takeover)
}

/// The tree was taken over in the second absence, and goes on.
fn away_twice(space: &Space, world: &World) -> bool {
    let absent = |message: &&Message| matches!(message, Message::Absent { .. });
    world.log.iter().filter(absent).count() == 2 && goes_on_elsewhere(space, world)
}

/// The tree was taken over from a node that declared the other uptime, and the declaration was
/// decided after that node was recorded as absent.
fn declared_while_away(_: &Space, world: &World) -> bool {
    let is_absent = |message: &Message| matches!(message, Message::Absent { node: 0 });
    let mut since = world.log.iter().skip_while(|message| !is_absent(message));
    since.any(|message| matches!(message, Message::Declare { .. }))
        && since.any(|message| matches!(message, Message::TakeOver { .. }))
}

/// The tree was taken over from a node that has declared itself again, after it withdrew what it
/// had declared first.
fn declared_again(_: &Space, world: &World) -> bool {
    let taken_over = |message: &Message| matches!(message, Message::TakeOver { .. });
    world.declarations() == 2
        && world.was_sent(&Message::Withdraw { number: 0 })
        && world.log.iter().any(taken_over)
}

/// The tree was taken over from a node that was removed, and goes on.
fn goes_on_after_a_removal(space: &Space, world: &World) -> bool {
    let removed = |message: &Message| matches!(message, Message::Remove { .. });
    world.log.iter().any(removed) && goes_on_elsewhere(space, world)
}

/// The tree went to another node by itself, and was taken over from that one.
fn taken_over_where_it_went(space: &Space, world: &World) -> bool {
    let took_over = |message: &Message| matches!(message, Message::TakeOver { held: 2, .. });
    space.control(&world.log).holder() == (0, 3) && world.log.iter().any(took_over)
}

/// A node is away and may be back, by clocks that drift apart.
#[test]
fn a_node_that_is_away_stops_before_another_goes_on() {
    check(Space {
        drift: SECOND,
        reachable: vec![
            ("the tree goes on elsewhere", goes_on_elsewhere),
            ("its holder goes on after all", goes_on_after_all),
            ("a takeover comes too late", came_too_late),
        ],
        ..Space::new(Declared::OftenOffline, 3)
    });
}

/// A node is away, back, and away again: what it said of the first time comes late, and what the
/// other counted then does not count now.
#[test]
fn a_node_that_is_away_again_stops_before_another_goes_on() {
    check(Space {
        absences: vec![0, 0],
        reachable: vec![("the tree goes on elsewhere", away_twice)],
        ..Space::new(Declared::OftenOffline, 4)
    });
}

/// Whichever node starts again has forgotten when it was confirmed, and since when the other is
/// away.
#[test]
fn a_node_that_starts_again_does_not_count_on_what_it_forgot() {
    check(Space {
        restarts: 2,
        reachable: vec![("the tree goes on elsewhere", goes_on_elsewhere)],
        ..Space::new(Declared::OftenOffline, 3)
    });
}

/// A node declares how long it is there, is away before it hears that this was decided, and starts
/// again.
#[test]
fn a_node_that_changes_its_term_stops_before_another_goes_on() {
    for uptime in [Declared::AlwaysOn, Declared::OftenOffline] {
        check(Space {
            declarations: 1,
            restarts: 1,
            reachable: vec![("it is decided while the node is away", declared_while_away)],
            ..Space::new(uptime, 3)
        });
    }
}

/// A node declares something else before it hears what came of the last, which it withdraws first.
/// Whichever of these are decided, and in whatever order it hears of them, another may go by any.
#[test]
fn a_node_that_declares_again_stops_before_another_goes_on() {
    for uptime in [Declared::AlwaysOn, Declared::OftenOffline] {
        check(Space {
            declarations: 2,
            reachable: vec![("it has declared itself again", declared_again)],
            ..Space::new(uptime, 3)
        });
    }
}

/// A node is removed, whether it was away or goes on without having heard.
#[test]
fn a_node_that_is_removed_stops_before_another_goes_on() {
    check(Space {
        removals: 1,
        reachable: vec![("the tree goes on elsewhere", goes_on_after_a_removal)],
        ..Space::new(Declared::OftenOffline, 3)
    });
}

/// The tree goes to a node that may be away by then.
#[test]
fn a_tree_that_goes_to_a_node_that_is_away_is_taken_over_from_there() {
    check(Space {
        absences: vec![1],
        roams: 1,
        reachable: vec![("the tree is taken over", taken_over_where_it_went)],
        ..Space::new(Declared::OftenOffline, 4)
    });
}
