//! Two nodes apply one log of commands, one at a time, in batches or by snapshot, while each
//! delegates and archives children on its own. Stateright visits every reachable state and
//! checks in each that the Space keeps its promises.
//!
//! A node here is a set of tables. Each step loads the values from them, calls the functions a
//! store calls, and writes what they return: the path a store follows.
#![expect(clippy::unwrap_used, reason = "test helpers fail by panicking")]
use crate::support::*;
use enco_core::{
    CommandId, IfTaken, Member, NodeId, RegistrationId, SecretName, SessionId, SessionName,
};
use enco_space::{
    Command, CommandBody, Control, ControlWrite, Decision, Listing, Local, LocalWrite, Rejection,
    Row, Sealed, SecretRecord, SpaceVersion, align, violations,
};
use stateright::{Checker, Model, Property};
use std::collections::{BTreeMap, BTreeSet};

/// What the checker may do: send these commands and delegate these children.
struct Space {
    nodes: [NodeId; 2],
    commands: Vec<Command>,
    /// Each child that may be delegated, with its parent.
    children: Vec<(SessionId, SessionId)>,
    longest_log: usize,
    /// What some reachable state must show, so that the promises are not kept vacuously.
    reachable: Vec<(&'static str, Predicate)>,
}

type Predicate = fn(&Space, &World) -> bool;

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
struct World {
    /// The agreed order of commands, each by its index in the model.
    log: Vec<usize>,
    nodes: [Tables; 2],
}

/// One node's database: the control-plane tables, its own rows, and what the checks remember.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
struct Tables {
    /// How many log entries the control-plane tables reflect.
    applied: usize,
    version: Option<SpaceVersion>,
    /// The members, keyed by node as the table is; the table also keeps names unique.
    members: BTreeMap<NodeId, Member>,
    roots: BTreeMap<SessionId, Listing>,
    /// The numbers of the recorded registrations, in the order written.
    registrations: Vec<RegistrationId>,
    /// Each secret's record, keyed by name as the table is; the members a value is sealed to
    /// are rows that refer to the members' table.
    secrets: BTreeMap<SecretName, SecretRecord>,
    decisions: BTreeMap<CommandId, Decision>,
    sessions: BTreeMap<SessionId, Row>,
    /// The name of each row, which the table's index keeps unique among unarchived rows.
    names: BTreeMap<SessionId, SessionName>,
    /// The children this node archived on its own.
    child_archives: BTreeSet<SessionId>,
    /// How many halts from a root's archive each Session received.
    halts: BTreeMap<SessionId, u32>,
    /// Whether a batch ever left a value other than the one its rows load as.
    unfaithful: bool,
    /// Whether a snapshot ever archived Sessions here.
    archived_by_snapshot: bool,
    /// Whether a secret was ever written with another version than one after its record's.
    miscounted: bool,
    /// Whether a removed secret was ever set again here.
    set_after_removal: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Step {
    /// Append a command to the log; one command may be sent a second time.
    Send(usize),
    /// Apply the next `batch` entries in one transaction.
    Apply { node: usize, batch: usize },
    /// Take the control-plane tables of the other node, which is ahead.
    Install { node: usize },
    /// Create a child under a parent that is unarchived on this node.
    Delegate { node: usize, child: usize },
    /// Archive a child and its subtree in a transaction of this node alone.
    ArchiveChild { node: usize, child: usize },
}

impl Tables {
    /// The value a store loads, with the decisions of `decided` among those recorded.
    fn control(&self, decided: impl IntoIterator<Item = CommandId>) -> Control {
        let decided = decided
            .into_iter()
            .filter(|command| self.decisions.contains_key(command));
        match self.version {
            None => Control::unfounded(decided),
            Some(_) => Control::founded(
                self.members.values().cloned(),
                self.roots.values().cloned(),
                self.registrations.last().copied(),
                self.secrets.values().cloned(),
                decided,
            ),
        }
    }

    fn whole_control(&self) -> Control {
        self.control(self.decisions.keys().copied())
    }

    fn local(&self, node: NodeId) -> Local {
        let rows = self.sessions.iter();
        Local::new(node, rows.map(|(session, row)| (*session, *row)))
    }

    /// Whether the control-plane tables, which nodes must agree on, equal those of `other`.
    fn agrees(&self, other: &Tables) -> bool {
        self.version == other.version
            && self.members == other.members
            && self.roots == other.roots
            && self.registrations == other.registrations
            && self.secrets == other.secrets
            && self.decisions == other.decisions
    }

    /// Apply the batch and write what it returns; the value it leaves behind.
    fn decide(&mut self, batch: &[&Command]) -> Control {
        let mut control = self.whole_control();
        // A store may load only the decisions of the commands it is about to apply.
        let mut narrow = self.control(batch.iter().map(|command| command.id));
        for command in batch {
            let decided = control.apply(command);
            self.unfaithful |= narrow.apply(command) != decided;
            let Some(decided) = decided else {
                continue;
            };
            for write in decided.writes {
                match write {
                    ControlWrite::Version(version) => self.version = Some(version),
                    ControlWrite::Member(member) => self.add_member(member),
                    ControlWrite::Root(root) => {
                        let listing = Listing {
                            root,
                            archived_at: None,
                        };
                        assert!(self.roots.insert(listing.root.id(), listing).is_none());
                    }
                    ControlWrite::Archive { root, at } => {
                        self.roots.get_mut(&root).unwrap().archived_at = Some(at);
                    }
                    ControlWrite::Registration(registration) => {
                        self.registrations.push(registration.id());
                    }
                    ControlWrite::Secret(secret) => self.record_secret(secret),
                    ControlWrite::Reseal { name, sealed } => self.reseal(&name, sealed),
                }
            }
            let recorded = self.decisions.insert(command.id, decided.decision);
            assert!(recorded.is_none());
        }
        self.applied += batch.len();
        self.unfaithful |= control != self.whole_control();
        control
    }

    /// One transaction: apply the batch, then make this node's rows follow.
    fn apply(&mut self, node: NodeId, batch: &[&Command]) {
        let control = self.decide(batch);
        self.follow(node, &control);
    }

    /// One transaction: replace the control-plane tables, then make this node's rows follow.
    fn install(&mut self, node: NodeId, snapshot: &Tables) {
        self.applied = snapshot.applied;
        self.version = snapshot.version;
        self.members.clone_from(&snapshot.members);
        self.roots.clone_from(&snapshot.roots);
        self.registrations.clone_from(&snapshot.registrations);
        self.secrets.clone_from(&snapshot.secrets);
        self.decisions.clone_from(&snapshot.decisions);
        let control = self.whole_control();
        self.archived_by_snapshot |= self.follow(node, &control);
    }

    /// Write what alignment asks for; whether it archived any Session.
    fn follow(&mut self, node: NodeId, control: &Control) -> bool {
        let mut archived = false;
        for write in align(control, &self.local(node)) {
            match write {
                LocalWrite::Materialize(root) => self.insert(root.id(), None, root.name().clone()),
                LocalWrite::Archive(taken) => {
                    self.sessions.get_mut(&taken.session).unwrap().archived = true;
                    *self.halts.entry(taken.session).or_default() += 1;
                    archived = true;
                }
            }
        }
        archived
    }

    /// Insert a member, as one statement against the table's keys: the node and the name are
    /// each unique.
    fn add_member(&mut self, member: Member) {
        assert!(
            !self.members.values().any(|taken| taken.name == member.name),
            "a member is already named {}",
            member.name
        );
        assert!(self.members.insert(member.node, member).is_none());
    }

    /// Replace a secret's record, whose value may be sealed only to members, and remember how
    /// its version and value changed.
    fn record_secret(&mut self, secret: SecretRecord) {
        let sealed_to = secret.sealed.iter().flat_map(|sealed| &sealed.to);
        for node in sealed_to {
            assert!(self.members.contains_key(node), "{node} is not a member");
        }
        let earlier = self.secrets.get(&secret.name);
        self.miscounted |= secret.version != earlier.map_or(0, |earlier| earlier.version) + 1;
        self.set_after_removal |=
            secret.sealed.is_some() && earlier.is_some_and(|earlier| earlier.sealed.is_none());
        self.secrets.insert(secret.name.clone(), secret);
    }

    /// Replace the sealed value of a secret that holds one, as an update of its row and of the
    /// rows that name the members it is sealed to; the version is not written.
    fn reseal(&mut self, name: &SecretName, sealed: Sealed) {
        for node in &sealed.to {
            assert!(self.members.contains_key(node), "{node} is not a member");
        }
        let record = self.secrets.get_mut(name).unwrap();
        assert!(
            record.sealed.is_some(),
            "{name} holds no value to seal anew"
        );
        record.sealed = Some(sealed);
    }

    /// Insert an unarchived row, as one statement against the table's index on names: no other
    /// unarchived row may have the name at that moment.
    fn insert(&mut self, session: SessionId, parent: Option<SessionId>, name: SessionName) {
        let taken = self
            .sessions
            .iter()
            .any(|(other, row)| !row.archived && self.names[other] == name);
        assert!(!taken, "an unarchived row is already named {name}");
        let row = Row {
            parent,
            archived: false,
        };
        assert!(self.sessions.insert(session, row).is_none());
        self.names.insert(session, name);
    }

    /// Archive `child` and every unarchived Session under it, as its parent's holder does.
    fn archive_child(&mut self, child: SessionId) {
        let mut subtree = BTreeSet::from([child]);
        loop {
            let below: Vec<_> = self
                .sessions
                .iter()
                .filter(|(session, row)| {
                    !row.archived
                        && !subtree.contains(*session)
                        && row.parent.is_some_and(|parent| subtree.contains(&parent))
                })
                .map(|(session, _)| *session)
                .collect();
            if below.is_empty() {
                break;
            }
            subtree.extend(below);
        }
        for session in subtree {
            self.sessions.get_mut(&session).unwrap().archived = true;
        }
        self.child_archives.insert(child);
    }

    /// The Sessions a root's archive took: those under a root the control plane archived, with
    /// no archive of this node's own between them and the root.
    fn archived_with_roots(&self) -> BTreeMap<SessionId, u32> {
        let taken = |session: &&SessionId| {
            let mut session = **session;
            loop {
                match self.sessions[&session].parent {
                    None => {
                        let listing = self.roots.get(&session);
                        return listing.is_some_and(|listing| listing.archived_at.is_some());
                    }
                    Some(_) if self.child_archives.contains(&session) => return false,
                    Some(parent) => session = parent,
                }
            }
        };
        self.sessions
            .keys()
            .filter(taken)
            .map(|session| (*session, 1))
            .collect()
    }
}

impl Space {
    fn batch(&self, entries: &[usize]) -> Vec<&Command> {
        entries.iter().map(|entry| &self.commands[*entry]).collect()
    }

    /// The control-plane tables that applying `log` from nothing, one command at a time, gives.
    fn replayed(&self, log: &[usize]) -> Tables {
        let mut tables = Tables::default();
        for entry in log {
            tables.decide(&[&self.commands[*entry]]);
        }
        tables
    }
}

impl Model for Space {
    type State = World;
    type Action = Step;

    fn init_states(&self) -> Vec<World> {
        vec![World::default()]
    }

    fn actions(&self, world: &World, steps: &mut Vec<Step>) {
        if world.log.len() < self.longest_log {
            let sent = |command| world.log.iter().filter(|sent| **sent == command).count();
            let resent = (0..self.commands.len()).any(|command| sent(command) > 1);
            steps.extend(
                (0..self.commands.len())
                    .filter(|command| sent(*command) == 0 || (sent(*command) == 1 && !resent))
                    .map(Step::Send),
            );
        }
        for (node, tables) in world.nodes.iter().enumerate() {
            let pending = world.log.len() - tables.applied;
            steps.extend(
                BTreeSet::from([1, pending])
                    .into_iter()
                    .filter(|batch| (1..=pending).contains(batch))
                    .map(|batch| Step::Apply { node, batch }),
            );
            if world.nodes[1 - node].applied > tables.applied {
                steps.push(Step::Install { node });
            }
            for (child, (session, parent)) in self.children.iter().enumerate() {
                let unarchived = |session| {
                    tables
                        .sessions
                        .get(session)
                        .is_some_and(|row| !row.archived)
                };
                let exists = world
                    .nodes
                    .iter()
                    .any(|tables| tables.sessions.contains_key(session));
                if unarchived(parent) && !exists {
                    steps.push(Step::Delegate { node, child });
                }
                if unarchived(session) {
                    steps.push(Step::ArchiveChild { node, child });
                }
            }
        }
    }

    fn next_state(&self, world: &World, step: Step) -> Option<World> {
        let mut world = world.clone();
        match step {
            Step::Send(command) => world.log.push(command),
            Step::Apply { node, batch } => {
                let tables = &mut world.nodes[node];
                let batch = self.batch(&world.log[tables.applied..tables.applied + batch]);
                tables.apply(self.nodes[node], &batch);
            }
            Step::Install { node } => {
                let snapshot = world.nodes[1 - node].clone();
                world.nodes[node].install(self.nodes[node], &snapshot);
            }
            Step::Delegate { node, child } => {
                let (session, parent) = self.children[child];
                let tables = &mut world.nodes[node];
                let name = tables.names[&parent]
                    .child(&format!("child-{child}"))
                    .unwrap();
                tables.insert(session, Some(parent), name);
            }
            Step::ArchiveChild { node, child } => {
                world.nodes[node].archive_child(self.children[child].0);
            }
        }
        Some(world)
    }

    fn properties(&self) -> Vec<Property<Self>> {
        let always: [(&'static str, Predicate); 6] = [
            ("a founded node breaks no promise", keeps_promises),
            (
                "a node holds what its log decides one by one",
                follows_its_log,
            ),
            ("a batch leaves the value its rows load as", faithful),
            (
                "registrations are numbered from one in order",
                numbered_in_order,
            ),
            (
                "a root's archive halts each Session it takes once",
                halted_once,
            ),
            (
                "a secret's version goes up by one at every set and removal",
                counted_by_one,
            ),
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

/// After every transaction of a founded node, `violations` finds nothing.
fn keeps_promises(space: &Space, world: &World) -> bool {
    world.nodes.iter().zip(space.nodes).all(|(tables, node)| {
        tables.version.is_none()
            || violations(&tables.whole_control(), &tables.local(node)).is_empty()
    })
}

/// However a node came to reflect a prefix of the log, in batches or by snapshot, its
/// control-plane tables are those that applying the prefix one command at a time gives. So two
/// nodes at one position agree.
fn follows_its_log(space: &Space, world: &World) -> bool {
    world
        .nodes
        .iter()
        .all(|tables| tables.agrees(&space.replayed(&world.log[..tables.applied])))
}

/// What a batch leaves in memory equals what its rows load as, and loading only the batch's
/// own decisions changes nothing it returns.
fn faithful(_: &Space, world: &World) -> bool {
    world.nodes.iter().all(|tables| !tables.unfaithful)
}

fn numbered_in_order(_: &Space, world: &World) -> bool {
    world.nodes.iter().all(|tables| {
        let numbers = tables
            .registrations
            .iter()
            .map(|registration| registration.0);
        numbers.eq((1..).take(tables.registrations.len()))
    })
}

/// A secret's every set and removal on a node gives it the version after its record's, also
/// after a snapshot replaced the record.
fn counted_by_one(_: &Space, world: &World) -> bool {
    world.nodes.iter().all(|tables| !tables.miscounted)
}

/// On a founded node, the Sessions that received a root's halt are exactly those its archive
/// took, each once.
fn halted_once(_: &Space, world: &World) -> bool {
    world
        .nodes
        .iter()
        .all(|tables| tables.version.is_none() || tables.halts == tables.archived_with_roots())
}

/// An archived root and an unarchived one have the same name.
fn name_freed(_: &Space, world: &World) -> bool {
    world.nodes.iter().any(|tables| {
        let named = |archived: bool| {
            tables
                .roots
                .values()
                .filter(move |listing| listing.archived_at.is_some() == archived)
                .map(|listing| listing.root.name())
                .collect::<BTreeSet<_>>()
        };
        !named(true).is_disjoint(&named(false))
    })
}

fn suffixed(_: &Space, world: &World) -> bool {
    world.nodes.iter().any(|tables| {
        tables
            .roots
            .values()
            .any(|listing| listing.root.name().as_str() == "main-2")
    })
}

/// Root 9 has the name root 10 released, on the node that has rows for both: the later root
/// has the smaller identity.
fn smaller_identity_takes_released_name(_: &Space, world: &World) -> bool {
    let tables = &world.nodes[0];
    let row = |root: u32| tables.sessions.get(&session(root));
    row(10).is_some_and(|old| old.archived)
        && row(9).is_some_and(|new| !new.archived)
        && tables.names[&session(9)] == tables.names[&session(10)]
}

/// A node applied a log entry that repeats an earlier one in the way `repeats` says.
fn reapplied(world: &World, repeats: impl Fn(usize, usize) -> bool) -> bool {
    let log = &world.log;
    (0..log.len())
        .find(|entry| {
            log[..*entry]
                .iter()
                .any(|earlier| repeats(*earlier, log[*entry]))
        })
        .is_some_and(|entry| world.nodes.iter().any(|tables| tables.applied > entry))
}

/// The same command arrived twice.
fn applied_twice(_: &Space, world: &World) -> bool {
    reapplied(world, |earlier, later| earlier == later)
}

/// A retry arrived under the identity of a decided command, carrying another body.
fn retried_with_another_body(space: &Space, world: &World) -> bool {
    let commands = &space.commands;
    reapplied(world, |earlier, later| {
        earlier != later && commands[earlier].id == commands[later].id
    })
}

/// A snapshot archived a root together with a descendant, which no command applied here did.
fn archived_by_snapshot(_: &Space, world: &World) -> bool {
    world
        .nodes
        .iter()
        .any(|tables| tables.archived_by_snapshot && tables.halts.len() > 1)
}

fn rejected_as_not_next(world: &World, command: u32) -> bool {
    let command: CommandId = id(command);
    world.nodes.iter().any(|tables| {
        matches!(
            tables.decisions.get(&command),
            Some(Decision::Rejected {
                reason: Rejection::NotNext { .. }
            })
        )
    })
}

/// Two proposers prepared against the same latest registration; the control plane told the
/// second so.
fn second_proposer_rejected(_: &Space, world: &World) -> bool {
    rejected_as_not_next(world, 3)
}

/// A registration that skips a number was rejected.
fn gap_rejected(_: &Space, world: &World) -> bool {
    rejected_as_not_next(world, 5)
}

/// Some node decided a command as rejected for `reason`.
fn rejected(world: &World, reason: &Rejection) -> bool {
    let reason = Decision::from(reason.clone());
    let decided = |tables: &Tables| {
        tables
            .decisions
            .values()
            .any(|decision| *decision == reason)
    };
    world.nodes.iter().any(decided)
}

/// Some node decided the command numbered `command` as `decision`.
fn decided(world: &World, command: u32, decision: &Decision) -> bool {
    let command: CommandId = id(command);
    let decided = |tables: &Tables| tables.decisions.get(&command) == Some(decision);
    world.nodes.iter().any(decided)
}

/// A value sealed to a node that is not a member was rejected.
fn sealed_to_others_rejected(_: &Space, world: &World) -> bool {
    rejected(world, &Rejection::SealedToOthers)
}

/// A secret was set after a join had read it, and the join was rejected.
fn join_rejected_after_a_set(_: &Space, world: &World) -> bool {
    decided(world, 3, &Rejection::SecretsChanged.into())
}

/// A node joined after a set had sealed its value to the members before, and the set was
/// rejected.
fn set_rejected_after_a_join(_: &Space, world: &World) -> bool {
    decided(world, 4, &Rejection::SealedToOthers.into())
}

/// The join prepared again, after the set, was accepted.
fn joined_on_the_second_attempt(_: &Space, world: &World) -> bool {
    decided(world, 3, &Rejection::SecretsChanged.into()) && decided(world, 5, &Decision::Joined)
}

/// The node joined a second time and was told so.
fn joined_again(_: &Space, world: &World) -> bool {
    decided(world, 5, &Decision::AlreadyJoined)
}

fn name_taken(_: &Space, world: &World) -> bool {
    rejected(world, &Rejection::NameTaken)
}

fn set_after_removal(_: &Space, world: &World) -> bool {
    world.nodes.iter().any(|tables| tables.set_after_removal)
}

fn registered_three(_: &Space, world: &World) -> bool {
    world
        .nodes
        .iter()
        .any(|tables| tables.registrations.len() == 3)
}

fn create(number: u32, session: u32, node: NodeId, if_taken: IfTaken) -> Command {
    let root = root(session, "main", node);
    command(number, CommandBody::CreateRoot { root, if_taken })
}

fn archive(number: u32, root: u32) -> Command {
    let (root, at) = (session(root), at(50));
    command(number, CommandBody::ArchiveRoot { root, at })
}

fn register(number: u32, registration_number: u64) -> Command {
    let registration = registration(registration_number);
    command(number, CommandBody::Register(registration))
}

fn check(space: Space) {
    space.checker().spawn_bfs().join().assert_properties();
}

/// A new installation and a second node. Four roots take, share and release one name; the
/// first has a child and a grandchild, and one that may take the name after it has the smaller
/// identity.
#[test]
fn roots_keep_their_promises_in_every_reachable_state() {
    let nodes = [id(100), id(101)];
    check(Space {
        nodes,
        commands: vec![
            found(1),
            create(2, 10, nodes[0], IfTaken::Reuse),
            create(3, 11, nodes[0], IfTaken::Suffix),
            create(4, 9, nodes[0], IfTaken::Reuse),
            create(5, 12, nodes[1], IfTaken::Reuse),
            archive(6, 10),
        ],
        children: vec![(session(20), session(10)), (session(21), session(20))],
        longest_log: 5,
        reachable: vec![
            ("an archive frees a name", name_freed),
            ("a taken name gets a suffix", suffixed),
            (
                "a smaller identity takes a released name",
                smaller_identity_takes_released_name,
            ),
            ("a command is applied twice", applied_twice),
            ("a snapshot archives a subtree", archived_by_snapshot),
        ],
    });
}

/// A creation is retried under its identity with a new root, as a connection does after a
/// crash: whichever arrives first is the root, also after it is archived. Founding is retried
/// under its identity by a founder of another name, as initializing again with another name
/// does: whichever arrives first is the member.
#[test]
fn a_retried_creation_keeps_its_promises_in_every_reachable_state() {
    let nodes = [id(100), id(101)];
    let renamed = member(100, "studio");
    check(Space {
        nodes,
        commands: vec![
            found(1),
            command(1, CommandBody::Found { founder: renamed }),
            create(2, 10, nodes[0], IfTaken::Suffix),
            create(2, 13, nodes[0], IfTaken::Suffix),
            archive(3, 10),
            archive(4, 13),
        ],
        children: vec![(session(20), session(10))],
        longest_log: 5,
        reachable: vec![
            ("a retry carries another body", retried_with_another_body),
            ("a snapshot archives a subtree", archived_by_snapshot),
        ],
    });
}

/// Proposers register against the same latest registration, and out of order.
#[test]
fn registrations_keep_their_promises_in_every_reachable_state() {
    check(Space {
        nodes: [id(100), id(101)],
        commands: vec![
            found(1),
            register(2, 1),
            register(3, 1),
            register(4, 2),
            register(5, 3),
        ],
        children: Vec::new(),
        longest_log: 5,
        reachable: vec![
            ("the second proposer is rejected", second_proposer_rejected),
            (
                "a registration that skips a number is rejected",
                gap_rejected,
            ),
            ("three registrations follow one another", registered_three),
            ("a command is applied twice", applied_twice),
        ],
    });
}

/// The owner sets a secret, removes it and sets it again, while a value sealed to a node that
/// is not a member arrives.
#[test]
fn secrets_keep_their_promises_in_every_reachable_state() {
    check(Space {
        nodes: [id(100), id(101)],
        commands: vec![
            found(1),
            set_secret(2, "token", &[100]),
            remove_secret(3, "token"),
            set_secret(4, "token", &[100]),
            set_secret(5, "token", &[100, 101]),
        ],
        children: Vec::new(),
        longest_log: 5,
        reachable: vec![
            (
                "a value sealed to others is rejected",
                sealed_to_others_rejected,
            ),
            ("a removed secret is set again", set_after_removal),
            ("a command is applied twice", applied_twice),
        ],
    });
}

/// A node joins while the owner sets a secret: whichever of the two arrives second was prepared
/// against what the first changed, and is rejected; the join is then prepared again. Another
/// node asks for the name the first one takes.
#[test]
fn a_join_keeps_its_promises_in_every_reachable_state() {
    let vps = || member(101, "vps");
    check(Space {
        nodes: [id(100), id(101)],
        commands: vec![
            found(1),
            set_secret(2, "token", &[100]),
            join(3, vps(), &[("token", 1)], &[100, 101]),
            set_secret(4, "token", &[100]),
            join(5, vps(), &[("token", 2)], &[100, 101]),
            join(6, member(102, "vps"), &[("token", 1)], &[100, 102]),
        ],
        children: Vec::new(),
        longest_log: 5,
        reachable: vec![
            ("a join is rejected after a set", join_rejected_after_a_set),
            ("a set is rejected after a join", set_rejected_after_a_join),
            (
                "a join prepared again is accepted",
                joined_on_the_second_attempt,
            ),
            ("a node joins a second time", joined_again),
            ("a taken name is refused", name_taken),
            ("a command is applied twice", applied_twice),
        ],
    });
}
