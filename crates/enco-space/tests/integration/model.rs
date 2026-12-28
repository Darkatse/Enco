//! Two nodes apply one log of commands, one at a time, in batches or by snapshot, while each
//! delegates and archives children in the trees it holds, and follows what the other does in
//! its own. Stateright visits every reachable state and checks in each that the Space keeps its
//! promises.
//!
//! A node here folds its control-plane state through [`Control`] alone, calls the functions a
//! store calls, and applies what they return: the path a store follows.
#![expect(clippy::unwrap_used, reason = "test helpers fail by panicking")]
use crate::support::*;
use enco_core::{
    Archive, CommandId, IfTaken, NodeId, Registration, SecretName, SecretRecord, SessionId,
    SessionName, SessionRef,
};
use enco_space::{
    ChangeHolderRejection, Command, CommandBody, Control, ControlWrite, Decision, JoinRejection,
    Joined, MemberState, NodeSession, NodeSessions, RegisterRejection, RelayChange,
    RemoveMemberRejection, ResealRejection, RootRecord, SetSecretRejection, SetVotersRejection,
    UpdateMemberRejection, align, violations,
};
use stateright::{Checker, Model, Property};
use std::collections::{BTreeMap, BTreeSet};

/// What the checker may do: send these commands and delegate these children.
struct Space {
    nodes: [NodeId; 2],
    commands: Vec<Command>,
    /// Each child that may be delegated, with its parent.
    children: Vec<(SessionId, SessionId)>,
    /// How many of the commands the log has from the start, in their order here.
    prepared: usize,
    longest_log: usize,
    /// What some reachable state must show, so that the promises are not kept vacuously.
    reachable: Vec<(&'static str, Predicate)>,
}

impl Default for Space {
    fn default() -> Self {
        Self {
            nodes: [id(100), id(101)],
            commands: Vec::new(),
            children: Vec::new(),
            prepared: 0,
            longest_log: 5,
            reachable: Vec::new(),
        }
    }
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
    sessions: BTreeMap<SessionId, Row>,
    /// The name of each row, which the table's index keeps unique in a tree among the rows no
    /// child's archive took.
    names: BTreeMap<SessionId, SessionName>,
    /// The commits to each tree as far as this node has them: all of a tree it holds, and as many
    /// as it followed of a tree the other holds.
    trees: BTreeMap<SessionId, Vec<TreeStep>>,
    /// How many halts from a root's archive each Session received.
    halts: BTreeMap<SessionId, u32>,
    /// Whether the rows that rebuild the control plane ever folded into another value than it.
    unfaithful: bool,
    /// Whether alignment after a snapshot ever halted Sessions here.
    halted_by_snapshot: bool,
    /// Whether a secret was ever written with another version than one after its record's.
    miscounted: bool,
    /// Whether a removed secret was ever set again here.
    set_after_removal: bool,
}

/// One Session's row, with whether its Inbox has the halt its archive brings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Row {
    root: SessionId,
    parent: Option<SessionId>,
    /// The child whose archive took the Session, itself or one it is under.
    archived_with: Option<SessionId>,
    has_archive_halt: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Step {
    /// Append a command to the log; one command may be sent a second time.
    Send(usize),
    /// Apply the next `batch` entries in one transaction.
    Apply { node: usize, batch: usize },
    /// Take the control-plane tables of the other node, which is ahead.
    Install { node: usize },
    /// Create a child under an unarchived parent, or archive a child with its subtree, in a
    /// tree this node holds.
    Commit { node: usize, step: TreeStep },
    /// Take the next commit to the tree of `root` from the other node, which has more of them.
    Follow { node: usize, root: SessionId },
}

/// One commit to a tree, of a child by its index in the model.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum TreeStep {
    Delegate(usize),
    Archive(usize),
}

impl Tables {
    fn node_sessions(&self) -> NodeSessions {
        let rows = self.sessions.iter();
        rows.map(|(session, row)| {
            let archived_with_child = row.archived_with.map(|top| Archive {
                top: SessionRef {
                    id: top,
                    name: self.names[&top].clone(),
                },
                by: None,
                at: at(0),
            });
            let of_root = || self.control.root(row.root).and_then(RootRecord::archive);
            let archive = archived_with_child.clone().or_else(of_root);
            let halt = archive.map(|archive| archive.halt(*session));
            let entry = NodeSession {
                root: row.root,
                parent: row.parent,
                archived_with_child,
                log_ended: false,
                waiting_halts: halt.filter(|_| row.has_archive_halt).into_iter().collect(),
            };
            (*session, entry)
        })
        .collect()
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
        self.align(node);
    }

    /// One transaction: replace the control plane with the rows of the other node's, then align.
    fn install(&mut self, node: NodeId, snapshot: &Tables) {
        self.applied = snapshot.applied;
        self.control = Control::from_writes(snapshot.control.writes()).unwrap();
        self.decisions.clone_from(&snapshot.decisions);
        self.halted_by_snapshot |= self.align(node);
    }

    /// Write what alignment asks for, a halt once however often it asks; whether it halted any
    /// Session.
    fn align(&mut self, node: NodeId) -> bool {
        let writes = align(&self.control, node, &self.node_sessions());
        for root in &writes.roots {
            self.insert(root.id(), root.id(), None, root.name().clone());
        }
        let mut halted = false;
        for halt in &writes.halts {
            let row = self.sessions.get_mut(&halt.session).unwrap();
            if !row.has_archive_halt {
                row.has_archive_halt = true;
                *self.halts.entry(halt.session).or_default() += 1;
                halted = true;
            }
        }
        halted
    }

    /// Insert a row, as one statement against the table's index on names: no other row of the
    /// tree that no child's archive took may have the name at that moment.
    fn insert(
        &mut self,
        session: SessionId,
        root: SessionId,
        parent: Option<SessionId>,
        name: SessionName,
    ) {
        let taken = self
            .sessions
            .iter()
            .filter(|(_, row)| row.root == root && row.archived_with.is_none())
            .any(|(other, _)| self.names[other] == name);
        assert!(!taken, "a row of the tree is already named {name}");
        let row = Row {
            root,
            parent,
            archived_with: None,
            has_archive_halt: false,
        };
        assert!(self.sessions.insert(session, row).is_none());
        self.names.insert(session, name);
    }

    /// Whether this node holds the tree of `root`.
    fn holds(&self, node: NodeId, root: SessionId) -> bool {
        let record = self.control.root(root);
        record.is_some_and(|record| record.held_by(node))
    }

    /// Whether `session` has a row that neither a child's archive nor its root's took.
    fn unarchived(&self, session: SessionId) -> bool {
        self.sessions.get(&session).is_some_and(|row| {
            let root = self.control.root(row.root);
            row.archived_with.is_none() && root.is_some_and(|root| root.archived_at.is_none())
        })
    }

    /// Write what `step` does to the rows of `node`, whichever node made it, and keep it among
    /// the commits of its tree.
    ///
    /// The holder gives the halts of a child's archive in the transaction that records it.
    fn commit(&mut self, space: &Space, node: NodeId, step: TreeStep) {
        let root = match step {
            TreeStep::Delegate(child) => {
                let (session, parent) = space.children[child];
                let root = self.sessions[&parent].root;
                let name = self.names[&parent].child(&format!("child-{child}"));
                self.insert(session, root, Some(parent), name.unwrap());
                root
            }
            TreeStep::Archive(child) => {
                let (session, _) = space.children[child];
                let root = self.sessions[&session].root;
                let held = self.holds(node, root);
                for taken in self.node_sessions().unarchived_subtree(session) {
                    let row = self.sessions.get_mut(&taken).unwrap();
                    row.archived_with = Some(session);
                    row.has_archive_halt = held;
                }
                root
            }
        };
        self.trees.entry(root).or_default().push(step);
    }

    /// The Sessions that `node` is to have given the halt of a root's archive: those of each
    /// tree it holds whose root the control plane archived, but those a child's archive took.
    fn halted_with_roots(&self, node: NodeId) -> BTreeMap<SessionId, u32> {
        self.sessions
            .iter()
            .filter(|(session, row)| {
                self.holds(node, row.root)
                    && row.archived_with.is_none()
                    && !self.unarchived(**session)
            })
            .map(|(session, _)| (*session, 1))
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
        vec![World {
            log: (0..self.prepared).collect(),
            nodes: Default::default(),
        }]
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
            let (this, other) = (self.nodes[node], &world.nodes[1 - node]);
            let holds = |session| {
                let row = tables.sessions.get(&session);
                row.is_some_and(|row| tables.holds(this, row.root))
            };
            for (child, (session, parent)) in self.children.iter().enumerate() {
                let created = world
                    .nodes
                    .iter()
                    .any(|tables| tables.sessions.contains_key(session));
                if holds(*parent) && tables.unarchived(*parent) && !created {
                    let step = TreeStep::Delegate(child);
                    steps.push(Step::Commit { node, step });
                }
                if holds(*session) && tables.unarchived(*session) {
                    let step = TreeStep::Archive(child);
                    steps.push(Step::Commit { node, step });
                }
            }
            for (root, made) in &other.trees {
                let taken = tables.trees.get(root).map_or(0, Vec::len);
                if tables.sessions.contains_key(root) && taken < made.len() {
                    steps.push(Step::Follow { node, root: *root });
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
            Step::Commit { node, step } => world.nodes[node].commit(self, self.nodes[node], step),
            Step::Follow { node, root } => {
                let taken = world.nodes[node].trees.get(&root).map_or(0, Vec::len);
                let step = world.nodes[1 - node].trees[&root][taken];
                world.nodes[node].commit(self, self.nodes[node], step);
            }
        }
        Some(world)
    }

    fn properties(&self) -> Vec<Property<Self>> {
        let always: [(&'static str, Predicate); 7] = [
            ("a node breaks no promise", keeps_promises),
            (
                "no two unarchived Sessions on a node have one name",
                names_are_unique,
            ),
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
                "a root's archive halts each Session it takes once, on its holder",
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

/// After every transaction of a node, `violations` finds nothing.
fn keeps_promises(space: &Space, world: &World) -> bool {
    let mut nodes = world.nodes.iter().zip(space.nodes);
    nodes
        .all(|(tables, node)| violations(&tables.control, node, &tables.node_sessions()).is_empty())
}

/// Whichever of a root's archive and the commits to its tree a node took first, a name leads to
/// at most one unarchived Session there.
fn names_are_unique(_: &Space, world: &World) -> bool {
    world.nodes.iter().all(|tables| {
        let unarchived = || {
            tables
                .names
                .iter()
                .filter(|(id, _)| tables.unarchived(**id))
        };
        let names: BTreeSet<_> = unarchived().map(|(_, name)| name).collect();
        names.len() == unarchived().count()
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

/// The Sessions that received a root's halt are exactly those its archive took on the node that
/// holds them, each once.
fn halted_once(space: &Space, world: &World) -> bool {
    let mut nodes = world.nodes.iter().zip(space.nodes);
    nodes.all(|(tables, node)| tables.halts == tables.halted_with_roots(node))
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
    let named = |root: u32| tables.names.get(&session(root));
    named(9).is_some()
        && named(9) == named(10)
        && tables.unarchived(session(9))
        && !tables.unarchived(session(10))
}

/// A node has a child in an archived tree of the other: whichever of the two reached it first.
fn followed_past_an_archive(space: &Space, world: &World) -> bool {
    world.nodes.iter().zip(space.nodes).any(|(tables, node)| {
        tables.sessions.iter().any(|(session, row)| {
            row.parent.is_some() && !tables.holds(node, row.root) && !tables.unarchived(*session)
        })
    })
}

/// The node that joined has a row for some root, and none for another that was archived first.
fn misses_an_archived_root(space: &Space, world: &World) -> bool {
    let tables = &world.nodes[1];
    let mut roots = tables.control.roots();
    tables.control.member_record(space.nodes[1]).is_some()
        && !tables.sessions.is_empty()
        && roots.any(|record| !tables.sessions.contains_key(&record.root.id()))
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

/// A snapshot brought the archive of a root with a descendant, which no command applied here did.
fn halted_by_snapshot(_: &Space, world: &World) -> bool {
    world
        .nodes
        .iter()
        .any(|tables| tables.halted_by_snapshot && tables.halts.len() > 1)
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

/// Whether the log has the command numbered `first` before the one numbered `then`.
fn in_order(space: &Space, world: &World, first: u32, then: u32) -> bool {
    let at = |number| {
        let sent = |sent: &usize| space.commands[*sent].id == id(number);
        world.log.iter().position(sent)
    };
    at(first)
        .zip(at(then))
        .is_some_and(|(first, then)| first < then)
}

fn witness_joined_after_a_set(space: &Space, world: &World) -> bool {
    in_order(space, world, 2, 3) && decided(world, 3, &Decision::Join(Ok(Joined::Now)))
}

fn set_after_a_witness(space: &Space, world: &World) -> bool {
    in_order(space, world, 3, 2) && decided(world, 2, &Decision::SetSecret(Ok(1)))
}

fn witness_removed(_: &Space, world: &World) -> bool {
    decided(world, 5, &Decision::RemoveMember(Ok(())))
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

fn three_vote(_: &Space, world: &World) -> bool {
    let mut nodes = world.nodes.iter();
    nodes.any(|tables| tables.control.voters().len() == 3)
}

fn founder_removed(_: &Space, world: &World) -> bool {
    let voters: BTreeSet<NodeId> = [id(101)].into();
    decided(world, 6, &Decision::RemoveMember(Ok(())))
        && world
            .nodes
            .iter()
            .any(|tables| tables.control.voters() == voters)
}

fn removed_node_named(_: &Space, world: &World) -> bool {
    // The witness has not joined in the shortest log that shows it.
    let nodes = [id(100), id(102)].into();
    let rejected = SetVotersRejection::NotMembers { nodes };
    decided(world, 4, &Decision::SetVoters(Err(rejected)))
        && decided(world, 6, &Decision::RemoveMember(Ok(())))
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
    let url = relay("https://203.0.113.7:8443").url;
    any_decided(
        world,
        &Decision::UpdateMember(Err(UpdateMemberRejection::RelayTaken { url })),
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

fn taken_over(_: &Space, world: &World) -> bool {
    decided(world, 6, &Decision::ChangeHolder(Ok(())))
}

fn holder_was_back(space: &Space, world: &World) -> bool {
    in_order(space, world, 4, 6)
        && decided(world, 5, &Decision::EndAbsence(Ok(())))
        && decided(
            world,
            6,
            &Decision::ChangeHolder(Err(ChangeHolderRejection::HolderBack)),
        )
}

/// The only absence it was in is the one it was removed in.
fn taken_over_from_a_removed_node(space: &Space, world: &World) -> bool {
    in_order(space, world, 7, 6) && taken_over(space, world)
}

fn removed_while_absent(space: &Space, world: &World) -> bool {
    in_order(space, world, 4, 7)
        && decided(world, 7, &Decision::RemoveMember(Ok(())))
        && !decided(world, 5, &Decision::EndAbsence(Ok(())))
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

/// A new installation and a second node, which joins at any time. Four roots take, share and
/// release one name; the first has a child and a grandchild, and one that may take the name after
/// it has the smaller identity.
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
            join(7, member(101, "vps"), &[], &[100, 101]),
        ],
        children: vec![(session(20), session(10)), (session(21), session(20))],
        reachable: vec![
            ("an archive frees a name", name_freed),
            ("a taken name gets a suffix", suffixed),
            (
                "a smaller identity takes a released name",
                smaller_identity_takes_released_name,
            ),
            ("a command is applied twice", applied_twice),
            (
                "a child follows the archive of its root",
                followed_past_an_archive,
            ),
            ("a snapshot halts a subtree", halted_by_snapshot),
            (
                "a member has no row for an archived root",
                misses_an_archived_root,
            ),
        ],
        ..Space::default()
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
        reachable: vec![
            ("a retry carries another body", retried_with_another_body),
            ("a snapshot halts a subtree", halted_by_snapshot),
        ],
        ..Space::default()
    });
}

/// Proposers register against the same latest registration, and out of order.
#[test]
fn registrations_keep_their_promises_in_every_reachable_state() {
    check(Space {
        commands: vec![
            found(1),
            register(2, 1),
            register(3, 1),
            register(4, 2),
            register(5, 3),
        ],
        reachable: vec![
            ("the second proposer is rejected", second_proposer_rejected),
            (
                "a registration that skips a number is rejected",
                gap_rejected,
            ),
            ("three registrations follow one another", registered_three),
            ("a command is applied twice", applied_twice),
        ],
        ..Space::default()
    });
}

/// The owner sets a secret, removes it and sets it again, while a value whose recipients do not
/// match the members arrives.
#[test]
fn secrets_keep_their_promises_in_every_reachable_state() {
    check(Space {
        commands: vec![
            found(1),
            set_secret(2, "token", &[100]),
            remove_secret(3, "token"),
            set_secret(4, "token", &[100]),
            set_secret(5, "token", &[100, 101]),
        ],
        reachable: vec![
            (
                "a value with mismatched recipients is rejected",
                recipients_mismatch_rejected,
            ),
            ("a removed secret is set again", set_after_removal),
            ("a command is applied twice", applied_twice),
        ],
        ..Space::default()
    });
}

/// A node joins while the owner sets a secret: whichever of the two arrives second was prepared
/// against what the first changed, and is rejected; the join is then prepared again. Another
/// node asks for the name the first one takes.
#[test]
fn a_join_keeps_its_promises_in_every_reachable_state() {
    let vps = || member(101, "vps");
    check(Space {
        commands: vec![
            found(1),
            set_secret(2, "token", &[100]),
            join(3, vps(), &[("token", 1)], &[100, 101]),
            set_secret(4, "token", &[100]),
            join(5, vps(), &[("token", 2)], &[100, 101]),
            join(6, member(102, "vps"), &[("token", 1)], &[100, 102]),
        ],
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
        ..Space::default()
    });
}

/// A witness joins and is removed while the owner sets a secret and creates a root: whichever
/// comes first, neither is rejected for the other, and the witness has neither the value nor a row.
#[test]
fn a_witness_keeps_its_promises_in_every_reachable_state() {
    let nodes = [id(100), id(101)];
    check(Space {
        nodes,
        commands: vec![
            found(1),
            set_secret(2, "token", &[100]),
            join(3, witness(101, "witness"), &[], &[]),
            create(4, 10, nodes[0], IfTaken::Reuse),
            remove_member(5, 101, &[], &[]),
        ],
        reachable: vec![
            ("a witness joins after a set", witness_joined_after_a_set),
            ("a set comes after a witness joined", set_after_a_witness),
            ("a witness is removed", witness_removed),
            ("a command is applied twice", applied_twice),
        ],
        ..Space::default()
    });
}

/// A member is removed while the owner sets a secret, then another node takes its name: whichever
/// of the removal and the set arrives second was prepared against what the first changed, and is
/// rejected. The founder, which votes, is never removed.
#[test]
fn a_removal_keeps_its_promises_in_every_reachable_state() {
    check(Space {
        commands: vec![
            found(1),
            join(2, member(101, "vps"), &[], &[100, 101]),
            set_secret(3, "token", &[100, 101]),
            remove_member(4, 101, &[("token", 1)], &[100]),
            remove_member(5, 101, &[], &[100]),
            join(6, member(102, "vps"), &[("token", 1)], &[100, 102]),
            remove_member(7, 100, &[], &[101]),
        ],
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
        ..Space::default()
    });
}

/// Others come to vote and the founder is removed, in any order of arrival: a list that names a
/// removed node and the removal of a node that votes are rejected, and in every state an odd number
/// of members votes, most of them full nodes.
#[test]
fn a_change_of_the_voters_keeps_its_promises_in_every_reachable_state() {
    check(Space {
        commands: vec![
            found(1),
            join(2, member(101, "vps"), &[], &[]),
            join(3, witness(102, "witness"), &[], &[]),
            set_voters(4, &[100, 101, 102]),
            set_voters(5, &[101]),
            remove_member(6, 100, &[], &[]),
        ],
        reachable: vec![
            ("three members vote", three_vote),
            ("the founder votes no more and is removed", founder_removed),
            ("a member that votes stays", voter_kept),
            ("a list names a removed node", removed_node_named),
            ("a command is applied twice", applied_twice),
        ],
        ..Space::default()
    });
}

/// A node that holds a root is recorded as absent, says that it is back, is removed, and has the
/// root taken over from it for the absence, in any order of arrival. In every state a node that was
/// removed is absent.
#[test]
fn an_absence_keeps_its_promises_in_every_reachable_state() {
    let nodes = [id(100), id(101)];
    let first = absence(101, 1);
    check(Space {
        nodes,
        commands: vec![
            found(1),
            join(2, member(101, "vps"), &[], &[]),
            create(3, 10, nodes[1], IfTaken::Reuse),
            begin_absence(4, 101),
            end_absence(5, first),
            take_over(6, 1, 100, first),
            remove_member(7, 101, &[], &[]),
        ],
        prepared: 3,
        longest_log: 6,
        reachable: vec![
            ("a tree is taken over for an absence", taken_over),
            ("its holder was back first", holder_was_back),
            (
                "a tree is taken over from a node that was removed",
                taken_over_from_a_removed_node,
            ),
            ("a node is removed while it is absent", removed_while_absent),
            ("a command is applied twice", applied_twice),
        ],
        ..Space::default()
    });
}

/// Members update their declared addresses and relay URLs, including contending for one relay
/// URL and releasing it; every reachable state converges and refolds faithfully.
#[test]
fn reachability_keeps_its_promises_in_every_reachable_state() {
    let run = || RelayChange::Run(relay("https://203.0.113.7:8443"));
    check(Space {
        commands: vec![
            found(1),
            join(2, member(101, "vps"), &[], &[100, 101]),
            update_member(3, 100, Some(&["203.0.113.7:4433"]), run(), None),
            update_member(4, 101, None, run(), None),
            update_member(5, 100, Some(&[]), RelayChange::Stop, None),
            update_member(6, 101, None, run(), None),
        ],
        reachable: vec![
            ("a taken relay URL is refused", relay_taken),
            (
                "a released relay URL is taken by another member",
                relay_changed,
            ),
            ("a command is applied twice", applied_twice),
        ],
        ..Space::default()
    });
}
