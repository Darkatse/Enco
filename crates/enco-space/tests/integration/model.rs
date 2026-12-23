//! Two nodes apply one log of commands, one at a time, in batches or by snapshot, while each
//! delegates and archives children on its own. Stateright visits every reachable state and
//! checks in each that the Space keeps its promises.
//!
//! A node here folds its control-plane state through [`Control`] alone, calls the functions a
//! store calls, and applies what they return: the path a store follows.
#![expect(clippy::unwrap_used, reason = "test helpers fail by panicking")]
use crate::support::*;
use enco_core::{
    CommandId, IfTaken, NodeId, Registration, SecretName, SecretRecord, SessionId, SessionName,
};
use enco_space::{
    Command, CommandBody, Control, ControlWrite, Decision, JoinRejection, Joined, MemberState,
    NodeSession, NodeSessionWrite, NodeSessions, RegisterRejection, RemoveMemberRejection,
    ResealRejection, SetReachabilityRejection, SetSecretRejection, align, violations,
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

/// One node's database: its folded control plane, decisions, own Sessions, and check probes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
struct Tables {
    /// How many log entries the control-plane tables reflect.
    applied: usize,
    control: Control,
    decisions: BTreeMap<CommandId, Decision>,
    sessions: BTreeMap<SessionId, NodeSession>,
    /// The name of each row, which the table's index keeps unique among unarchived rows.
    names: BTreeMap<SessionId, SessionName>,
    /// The children this node archived on its own.
    child_archives: BTreeSet<SessionId>,
    /// How many halts from a root's archive each Session received.
    halts: BTreeMap<SessionId, u32>,
    /// Whether the rows that rebuild the control plane ever folded into another value than it.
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
    fn node_sessions(&self, node: NodeId) -> NodeSessions {
        let rows = self.sessions.iter();
        NodeSessions::new(node, rows.map(|(session, entry)| (*session, *entry)))
    }

    /// Whether the control-plane tables, which nodes must agree on, equal those of `other`.
    fn agrees(&self, other: &Tables) -> bool {
        self.control == other.control && self.decisions == other.decisions
    }

    /// Apply the batch as a store does, with the commands of the batch decided before, and
    /// record each decision; note how each secret's record changed, from the rows written.
    fn decide(&mut self, batch: &[&Command]) {
        let decided: BTreeSet<CommandId> = batch
            .iter()
            .map(|command| command.id)
            .filter(|id| self.decisions.contains_key(id))
            .collect();
        let mut secrets: BTreeMap<SecretName, SecretRecord> = self
            .control
            .secrets()
            .map(|secret| (secret.name.clone(), secret.clone()))
            .collect();
        let newly = self.control.apply(batch.iter().copied(), &decided);
        for (command, decision, writes) in newly.unwrap() {
            for write in writes {
                if let ControlWrite::Secret(secret) = write {
                    let earlier = secrets.get(&secret.name);
                    let latest = earlier.map_or(0, |earlier| earlier.version);
                    self.miscounted |= secret.version != latest + 1;
                    self.set_after_removal |= secret.sealed.is_some()
                        && earlier.is_some_and(|earlier| earlier.sealed.is_none());
                    secrets.insert(secret.name.clone(), secret);
                }
            }
            assert!(self.decisions.insert(command, decision).is_none());
        }
        self.applied += batch.len();
        let refolded = Control::from_writes(self.control.writes()).unwrap();
        self.unfaithful |= refolded != self.control;
    }

    /// One transaction: apply the batch, then make this node's rows follow.
    fn apply(&mut self, node: NodeId, batch: &[&Command]) {
        self.decide(batch);
        self.follow(node);
    }

    /// One transaction: replace the control plane with the rows of the other node's, then align.
    fn install(&mut self, node: NodeId, snapshot: &Tables) {
        self.applied = snapshot.applied;
        self.control = Control::from_writes(snapshot.control.writes()).unwrap();
        self.decisions.clone_from(&snapshot.decisions);
        self.archived_by_snapshot |= self.follow(node);
    }

    /// Write what alignment asks for; whether it archived any Session.
    fn follow(&mut self, node: NodeId) -> bool {
        let mut archived = false;
        for write in align(&self.control, &self.node_sessions(node)) {
            match write {
                NodeSessionWrite::Materialize(root) => {
                    self.insert(root.id(), None, root.name().clone());
                }
                NodeSessionWrite::Archive { sessions, .. } => {
                    for session in sessions {
                        self.sessions.get_mut(&session).unwrap().archived = true;
                        *self.halts.entry(session).or_default() += 1;
                    }
                    archived = true;
                }
            }
        }
        archived
    }

    /// Insert an unarchived row, as one statement against the table's index on names: no other
    /// unarchived row may have the name at that moment.
    fn insert(&mut self, session: SessionId, parent: Option<SessionId>, name: SessionName) {
        let taken = self
            .sessions
            .iter()
            .any(|(other, row)| !row.archived && self.names[other] == name);
        assert!(!taken, "an unarchived row is already named {name}");
        let entry = NodeSession {
            parent,
            archived: false,
        };
        assert!(self.sessions.insert(session, entry).is_none());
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
                        let record = self.control.root(session);
                        return record.is_some_and(|record| record.archived_at.is_some());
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
            (
                "the rows that rebuild a node's control plane fold back into it",
                faithful,
            ),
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
        !tables.control.is_founded()
            || violations(&tables.control, &tables.node_sessions(node)).is_empty()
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

/// The rows that rebuild a node's control plane fold back into the same value: what a store
/// writes into its tables is what its replica reads when it starts again.
fn faithful(_: &Space, world: &World) -> bool {
    world.nodes.iter().all(|tables| !tables.unfaithful)
}

fn numbered_in_order(_: &Space, world: &World) -> bool {
    world.nodes.iter().all(|tables| {
        let numbers = tables
            .control
            .registrations()
            .iter()
            .map(|registration: &Registration| registration.id.0);
        numbers.eq((1..).take(tables.control.registrations().len()))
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
        .all(|tables| !tables.control.is_founded() || tables.halts == tables.archived_with_roots())
}

/// An archived root and an unarchived one have the same name.
fn name_freed(_: &Space, world: &World) -> bool {
    world.nodes.iter().any(|tables| {
        let named = |archived: bool| {
            tables
                .control
                .roots()
                .filter(move |record| record.archived_at.is_some() == archived)
                .map(|record| record.root.name())
                .collect::<BTreeSet<_>>()
        };
        !named(true).is_disjoint(&named(false))
    })
}

fn suffixed(_: &Space, world: &World) -> bool {
    world.nodes.iter().any(|tables| {
        tables
            .control
            .roots()
            .any(|record| record.root.name().as_str() == "main-2")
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
            Some(Decision::Register(Err(RegisterRejection::NotNext { .. })))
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

/// Some node decided any command with `decision`.
fn any_decided(world: &World, decision: &Decision) -> bool {
    world.nodes.iter().any(|tables| {
        tables
            .decisions
            .values()
            .any(|recorded| recorded == decision)
    })
}

/// Some node decided the command numbered `command` as `decision`.
fn decided(world: &World, command: u32, decision: &Decision) -> bool {
    let command: CommandId = id(command);
    world
        .nodes
        .iter()
        .any(|tables| tables.decisions.get(&command) == Some(decision))
}

/// A value whose recipients do not match the members was rejected.
fn recipients_mismatch_rejected(_: &Space, world: &World) -> bool {
    any_decided(
        world,
        &Decision::SetSecret(Err(SetSecretRejection::RecipientsMismatch)),
    )
}

/// A secret was set after a join had read it, and the join was rejected.
fn join_rejected_after_a_set(_: &Space, world: &World) -> bool {
    decided(
        world,
        3,
        &Decision::Join(Err(JoinRejection::Reseal(ResealRejection::SecretsChanged))),
    )
}

/// A node joined after a set had sealed its value to the members before, and the set was
/// rejected.
fn set_rejected_after_a_join(_: &Space, world: &World) -> bool {
    decided(
        world,
        4,
        &Decision::SetSecret(Err(SetSecretRejection::RecipientsMismatch)),
    )
}

/// The join prepared again, after the set, was accepted.
fn joined_on_the_second_attempt(_: &Space, world: &World) -> bool {
    decided(
        world,
        3,
        &Decision::Join(Err(JoinRejection::Reseal(ResealRejection::SecretsChanged))),
    ) && decided(world, 5, &Decision::Join(Ok(Joined::Now)))
}

/// The node joined a second time and was told so.
fn joined_again(_: &Space, world: &World) -> bool {
    decided(world, 5, &Decision::Join(Ok(Joined::Already)))
}

fn name_taken(_: &Space, world: &World) -> bool {
    any_decided(world, &Decision::Join(Err(JoinRejection::NameTaken)))
}

/// A secret was set after a removal had read none, and the removal was rejected.
fn removal_rejected_after_a_set(_: &Space, world: &World) -> bool {
    let changed = RemoveMemberRejection::Reseal(ResealRejection::SecretsChanged);
    decided(world, 5, &Decision::RemoveMember(Err(changed)))
}

/// A member was removed after a set had sealed its value to it too, and the set was rejected.
fn set_rejected_after_a_removal(_: &Space, world: &World) -> bool {
    decided(world, 5, &Decision::RemoveMember(Ok(())))
        && decided(
            world,
            3,
            &Decision::SetSecret(Err(SetSecretRejection::RecipientsMismatch)),
        )
}

/// A member that votes was asked to be removed, and stays.
fn voter_kept(_: &Space, world: &World) -> bool {
    any_decided(
        world,
        &Decision::RemoveMember(Err(RemoveMemberRejection::Votes)),
    )
}

/// A member and a removed node have the same name.
fn name_used_again(_: &Space, world: &World) -> bool {
    world.nodes.iter().any(|tables| {
        let control = &tables.control;
        control
            .member_records()
            .filter(|record| matches!(record.state, MemberState::Removed(_)))
            .any(|removed| control.members().any(|now| now.name == removed.member.name))
    })
}

fn relay_taken(_: &Space, world: &World) -> bool {
    any_decided(
        world,
        &Decision::SetReachability(Err(SetReachabilityRejection::RelayTaken)),
    )
}

fn relay_changed(_: &Space, world: &World) -> bool {
    world.nodes.iter().any(|tables| {
        tables
            .control
            .members()
            .any(|member| member.node == id(101) && member.relay.is_some())
    })
}

fn set_after_removal(_: &Space, world: &World) -> bool {
    world.nodes.iter().any(|tables| tables.set_after_removal)
}

fn registered_three(_: &Space, world: &World) -> bool {
    world
        .nodes
        .iter()
        .any(|tables| tables.control.registrations().len() == 3)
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

/// The owner sets a secret, removes it and sets it again, while a value whose recipients do not
/// match the members arrives.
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
                "a value with mismatched recipients is rejected",
                recipients_mismatch_rejected,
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

/// A member is removed while the owner sets a secret, then another node takes its name: whichever
/// of the removal and the set arrives second was prepared against what the first changed, and is
/// rejected. The founder, which votes, is never removed.
#[test]
fn a_removal_keeps_its_promises_in_every_reachable_state() {
    check(Space {
        nodes: [id(100), id(101)],
        commands: vec![
            found(1),
            join(2, member(101, "vps"), &[], &[100, 101]),
            set_secret(3, "token", &[100, 101]),
            remove_member(4, 101, &[("token", 1)], &[100]),
            remove_member(5, 101, &[], &[100]),
            join(6, member(102, "vps"), &[("token", 1)], &[100, 102]),
            remove_member(7, 100, &[], &[101]),
        ],
        children: Vec::new(),
        longest_log: 5,
        reachable: vec![
            (
                "a removal is rejected after a set",
                removal_rejected_after_a_set,
            ),
            (
                "a set is rejected after a removal",
                set_rejected_after_a_removal,
            ),
            ("a member that votes stays", voter_kept),
            ("a removed node's name is used again", name_used_again),
            ("a command is applied twice", applied_twice),
        ],
    });
}

/// Members update their declared addresses and relay URLs, including contending for one relay
/// URL and releasing it; every reachable state converges and refolds faithfully.
#[test]
fn reachability_keeps_its_promises_in_every_reachable_state() {
    let shared = relay("https://203.0.113.7:8443");
    check(Space {
        nodes: [id(100), id(101)],
        commands: vec![
            found(1),
            join(2, member(101, "vps"), &[], &[100, 101]),
            set_reachability(3, 100, &["203.0.113.7:4433"], Some(shared.clone())),
            set_reachability(4, 101, &[], Some(shared.clone())),
            set_reachability(5, 100, &[], None),
            set_reachability(6, 101, &[], Some(shared)),
        ],
        children: Vec::new(),
        longest_log: 5,
        reachable: vec![
            ("a taken relay URL is refused", relay_taken),
            (
                "a released relay URL is taken by another member",
                relay_changed,
            ),
            ("a command is applied twice", applied_twice),
        ],
    });
}
