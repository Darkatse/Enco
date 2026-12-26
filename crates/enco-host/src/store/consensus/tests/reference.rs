//! The store's control plane against a model kept in memory, over seeded runs of commands.
//!
//! One log goes to two databases of the same node. The first applies every entry, in batches cut
//! at random places; the second takes each step whole, by applying it or by installing a
//! snapshot of the first. After each step both hold what the model holds, break no promise of
//! the Space, and agree on this node's rows. Between steps the node's own facts change, the
//! same way on both, and a database may be closed and opened again.
mod follow;
mod membership;

use super::{model::Model, script::Script, *};
use crate::store::{consensus::Entry, registry, subtree};
use enco_kernel::Replaced;
use enco_space::{
    CommandBody, Control, Decision, JoinRejection, Joined, RegisterRejection, ResealRejection,
    SetSecretRejection, violations,
};
use openraft::{
    EntryPayload,
    type_config::alias::{EntryPayloadOf, LeaderIdOf, SnapshotOf},
    vote::RaftLeaderId,
};
use rand::RngExt;
use rusqlite::Connection;
use std::collections::BTreeMap;

const SEEDS: u64 = 32;
const STEPS: usize = 30;

#[test]
fn the_store_holds_what_the_model_holds_after_every_step() {
    let play = |seed| {
        let mut run = Run::new(seed);
        for step in 0..STEPS {
            run.step(&format!("seed {seed}, step {step}"));
        }
        run.met
    };
    let met = std::thread::scope(|scope| {
        let runs: Vec<_> = (0..SEEDS)
            .map(|seed| scope.spawn(move || play(seed)))
            .collect();
        runs.into_iter()
            .map(|run| run.join().unwrap())
            .fold(Met::default(), Met::or)
    });
    assert_eq!(met, Met::all());
}

/// The node's references name registrations, and a snapshot replaces the registrations under
/// them: one that lacks a registration the node runs is refused whole.
#[test]
fn a_snapshot_without_a_registration_the_node_runs_is_not_installed() {
    let mut run = Run::new(0);
    let mut step = 0;
    while run.references.is_empty() {
        run.step(&format!("step {step}"));
        step += 1;
    }
    // The control plane as it was when the Space had just been founded.
    let node = run.script.node;
    let mut founded = Replica::new(node);
    let found = EntryPayload::Normal(Proposal(Command::found(founder(node))));
    founded.apply(&[run.entry(1, found)]).unwrap();
    let earlier = machine::snapshot(founded.connection()).unwrap();
    run.stepping.install(&earlier).unwrap_err();
    run.check("after the refused snapshot");
}

/// What the runs came across. The checks say little unless all of it happened in some run.
#[derive(Debug, Default, PartialEq)]
struct Met {
    /// A command arrived again and changed nothing.
    repeated_command: bool,
    /// The control plane rejected a registration whose number did not follow the latest.
    rejected_registration: bool,
    /// The control plane rejected a value not sealed to exactly the members.
    rejected_secret: bool,
    /// A secret was set again after its removal.
    secret_set_after_removal: bool,
    /// A node joined, and a secret's value was sealed anew for it.
    value_sealed_anew: bool,
    /// The control plane rejected a join whose secrets were not those that held a value.
    rejected_join: bool,
    /// A node joined under the name of one that was removed.
    name_used_again: bool,
    /// A root's archive took a child with it.
    child_archived_with_its_root: bool,
    /// A database met a root already archived, and gave it no row.
    root_met_archived: bool,
    /// A tree came back to the node after another held it.
    tree_came_back: bool,
    /// A command was withdrawn before it was decided.
    withdrawn_command: bool,
    /// A snapshot replaced the registrations under references the node held to them.
    snapshot_under_references: bool,
    /// A database was closed and opened again.
    reopened: bool,
    /// An apply failed at its last write, and left nothing behind.
    failed_apply: bool,
    /// The node followed through a registration past another it had not followed.
    followed_past_a_registration: bool,
}

impl Met {
    fn all() -> Self {
        Self {
            repeated_command: true,
            rejected_registration: true,
            rejected_secret: true,
            secret_set_after_removal: true,
            value_sealed_anew: true,
            rejected_join: true,
            name_used_again: true,
            child_archived_with_its_root: true,
            root_met_archived: true,
            tree_came_back: true,
            withdrawn_command: true,
            snapshot_under_references: true,
            reopened: true,
            failed_apply: true,
            followed_past_a_registration: true,
        }
    }

    fn or(self, other: Self) -> Self {
        Self {
            repeated_command: self.repeated_command || other.repeated_command,
            rejected_registration: self.rejected_registration || other.rejected_registration,
            rejected_secret: self.rejected_secret || other.rejected_secret,
            secret_set_after_removal: self.secret_set_after_removal
                || other.secret_set_after_removal,
            value_sealed_anew: self.value_sealed_anew || other.value_sealed_anew,
            rejected_join: self.rejected_join || other.rejected_join,
            name_used_again: self.name_used_again || other.name_used_again,
            child_archived_with_its_root: self.child_archived_with_its_root
                || other.child_archived_with_its_root,
            root_met_archived: self.root_met_archived || other.root_met_archived,
            tree_came_back: self.tree_came_back || other.tree_came_back,
            withdrawn_command: self.withdrawn_command || other.withdrawn_command,
            snapshot_under_references: self.snapshot_under_references
                || other.snapshot_under_references,
            reopened: self.reopened || other.reopened,
            failed_apply: self.failed_apply || other.failed_apply,
            followed_past_a_registration: self.followed_past_a_registration
                || other.followed_past_a_registration,
        }
    }
}

/// A replica of the node, as the run drives it: its database, which the run may close and open
/// again between steps, and the control plane it holds.
struct Replica {
    dir: TempDir,
    node: NodeId,
    database: Option<Database>,
    /// The control plane as the replica holds it: read from the tables when it starts, and kept
    /// by applying and installing from then on.
    record: Control,
}

impl Replica {
    /// The replica of `node`, whose new database is given that identity instead of its own.
    fn new(node: NodeId) -> Self {
        let mut replica = Self {
            dir: tempfile::tempdir().unwrap(),
            node,
            database: None,
            record: Control::default(),
        };
        replica.reopen();
        replica
    }

    fn database(&mut self) -> &mut Database {
        self.database.as_mut().unwrap()
    }

    fn connection(&mut self) -> &mut Connection {
        &mut self.database().connection
    }

    /// Close the database and open it again, as a replica that stops and starts again.
    fn reopen(&mut self) {
        // The hold on the database ends with the connection that took it.
        self.database = None;
        let mut database = store::database::open(&self.dir.path().join("enco.db")).unwrap();
        database.node = self.node;
        self.record = control::load(&mut database.connection).unwrap();
        self.database = Some(database);
    }

    /// Apply `batch` as the state machine does.
    fn apply(&mut self, batch: &[Entry]) -> Result<(), StoreError> {
        let database = self.database.as_mut().unwrap();
        machine::apply(database, &mut self.record, batch)
    }

    /// Install `snapshot` as the state machine does.
    fn install(
        &mut self,
        snapshot: &SnapshotOf<TypeConfig, Vec<control::TableWrite>>,
    ) -> Result<(), StoreError> {
        self.record = machine::install(self.database(), &snapshot.meta, &snapshot.snapshot)?;
        Ok(())
    }

    /// Apply `batch` while the database refuses the last write an apply makes: the apply fails,
    /// and nothing it wrote before that stays. The replica stops on the failure, and starts again
    /// from the tables.
    fn fail_to_apply(&mut self, batch: &[Entry]) {
        let connection = self.connection();
        let before = (control::snapshot(connection).unwrap(), rows(connection));
        let position = machine::applied(connection).unwrap();
        connection
            .execute_batch(
                "CREATE TEMP TRIGGER refuse_position BEFORE UPDATE OF applied ON consensus_machine_state
                 BEGIN SELECT RAISE(FAIL, 'refused'); END",
            )
            .unwrap();
        self.apply(batch).unwrap_err();
        let connection = self.connection();
        connection
            .execute_batch("DROP TRIGGER refuse_position")
            .unwrap();
        let after = (control::snapshot(connection).unwrap(), rows(connection));
        assert_eq!(after, before);
        assert_eq!(machine::applied(connection).unwrap(), position);
        self.record = control::load(connection).unwrap();
    }
}

/// Every row of this node, with the inputs waiting for it.
fn rows(connection: &Connection) -> BTreeMap<SessionId, (SessionRecord, Vec<Event>)> {
    sessions::all(connection)
        .unwrap()
        .into_iter()
        .map(|row| {
            let pending = sessions::pending(connection, row.id).unwrap();
            (row.id, (row, pending))
        })
        .collect()
}

struct Run {
    script: Script,
    model: Model,
    log: Vec<Entry>,
    sent: Vec<Command>,
    /// Applies every entry, a batch at a time.
    applying: Replica,
    /// Takes each step whole: as one batch, or as a snapshot of `applying`.
    stepping: Replica,
    /// How many registrations the node has followed through, and what its follows wrote.
    followed: usize,
    references: BTreeMap<PluginId, PluginRecord>,
    configuration: Option<RegistrationId>,
    health: BTreeMap<GenerationCode, Health>,
    replaced: BTreeMap<RegistrationId, Replaced>,
    met: Met,
}

impl Run {
    fn new(seed: u64) -> Self {
        let node = NodeId::new();
        Self {
            script: Script::new(seed, node),
            model: Model::new(),
            log: Vec::new(),
            sent: Vec::new(),
            applying: Replica::new(node),
            stepping: Replica::new(node),
            followed: 0,
            references: BTreeMap::new(),
            configuration: None,
            health: BTreeMap::new(),
            replaced: BTreeMap::new(),
            met: Met::default(),
        }
    }

    fn step(&mut self, context: &str) {
        let first = self.log.len();
        for _ in 0..self.script.rng.random_range(1..=4) {
            let payload = if self.script.rng.random_bool(0.1) {
                EntryPayload::Blank
            } else {
                let command = self.script.command(&self.model, &self.sent);
                let removed = |name| {
                    let secret = self.model.control.secret(name);
                    secret.is_some_and(|secret: &SecretRecord| secret.sealed.is_none())
                };
                let after_removal = matches!(
                    &command.body,
                    CommandBody::SetSecret { name, .. } if removed(name)
                );
                match self.model.apply(&command) {
                    None => self.met.repeated_command = true,
                    Some(Decision::Register(Err(RegisterRejection::NotNext { .. }))) => {
                        self.met.rejected_registration = true;
                    }
                    Some(Decision::SetSecret(Err(SetSecretRejection::RecipientsMismatch))) => {
                        self.met.rejected_secret = true;
                    }
                    Some(Decision::SetSecret(Ok(_))) => {
                        self.met.secret_set_after_removal |= after_removal;
                    }
                    Some(Decision::Join(Ok(Joined::Now))) => {
                        self.met.value_sealed_anew |= matches!(
                            &command.body,
                            CommandBody::Join { secrets, .. } if !secrets.is_empty()
                        )
                    }
                    Some(Decision::Join(Err(JoinRejection::Reseal(
                        ResealRejection::SecretsChanged,
                    )))) => {
                        self.met.rejected_join = true;
                    }
                    Some(Decision::Withdrawn) => self.met.withdrawn_command = true,
                    Some(_) => {}
                }
                self.sent.push(command.clone());
                EntryPayload::Normal(Proposal(command))
            };
            let entry = self.entry(self.log.len() as u64 + 1, payload);
            self.log.push(entry);
        }
        let mut rest = &self.log[first..];
        while !rest.is_empty() {
            let (batch, later) = rest.split_at(self.script.rng.random_range(1..=rest.len()));
            if self.script.rng.random_bool(0.1) {
                self.applying.fail_to_apply(batch);
                self.met.failed_apply = true;
            }
            self.applying.apply(batch).unwrap();
            rest = later;
        }
        if self.script.rng.random_bool(0.5) {
            self.stepping.apply(&self.log[first..]).unwrap();
        } else {
            let taken = machine::snapshot(self.applying.connection()).unwrap();
            self.stepping.install(&taken).unwrap();
            self.met.snapshot_under_references |= !self.references.is_empty();
        }
        self.check(context);
        self.change_local_facts();
        for replica in [&mut self.applying, &mut self.stepping] {
            if self.script.rng.random_bool(0.2) {
                replica.reopen();
                self.met.reopened = true;
            }
        }
        self.check(context);
    }

    /// The entry at `index` of the log this node's replica wrote.
    fn entry(&self, index: u64, payload: EntryPayloadOf<TypeConfig>) -> Entry {
        let leader = LeaderIdOf::<TypeConfig>::new(1, ReplicaId::of(self.script.node));
        Entry {
            log_id: LogId::new(leader, index),
            payload,
        }
    }

    /// Both databases against the model, and against each other.
    fn check(&mut self, context: &str) {
        self.met.name_used_again |= membership::name_used_again(&self.model.control);
        let exported = self.model.exported();
        let position = self.log.last().map(|entry| entry.log_id.clone());
        let unfollowed = &self.model.control.registrations()[self.followed..];
        let node = self.script.node;
        for replica in [&mut self.applying, &mut self.stepping] {
            // The control plane the replica decides the next batch against is the one its tables
            // hold.
            assert_eq!(replica.record, self.model.control, "{context}");
            let connection = &*replica.connection();
            assert_eq!(
                control::snapshot(connection).unwrap(),
                exported,
                "{context}"
            );
            assert_eq!(machine::applied(connection).unwrap(), position, "{context}");
            let sessions = sessions::node_sessions(connection).unwrap();
            let found = violations(&self.model.control, node, &sessions);
            assert_eq!(found, [], "{context}");
            // An archived Session has the one halt that came with its archive, under the identity
            // every node derives for it, where its tree was held as it was archived: a child was
            // here, and a root is wherever its tree is now.
            for (row, pending) in rows(connection).values() {
                let record = self.model.control.root(row.root).unwrap();
                assert_eq!(row.binding, record.binding(), "{context}: {}", row.name);
                let held = row.binding.node == node;
                self.met.tree_came_back |= held && record.holder_changes.len() > 1;
                let with_child = row.archived_at != record.archived_at;
                let halts = usize::from(row.archived_at.is_some() && (held || with_child));
                assert_eq!(pending.len(), halts, "{context}: {}", row.name);
                for event in pending {
                    let EventBody::Halt(halt) = &event.body else {
                        panic!("{context}: {} waits for {:?}", row.name, event.body);
                    };
                    let top = halt.root.id;
                    let derived = EventId::halt_at(EventId::archive_halt(top), top, row.id);
                    assert_eq!(event.id, derived, "{context}: {}", row.name);
                    self.met.child_archived_with_its_root |=
                        self.model.control.root(halt.root.id).is_some() && halt.root.id != row.id;
                }
            }
            let read = registry::read(connection, NodeId::new()).unwrap();
            assert_eq!(read.node.plugins, self.references, "{context}");
            assert_eq!(read.node.configuration, self.configuration, "{context}");
            assert_eq!(read.node.health, self.health, "{context}");
            assert_eq!(read.node.replaced, self.replaced, "{context}");
            let accepted = self.model.control.registrations();
            assert_eq!(read.registrations, accepted, "{context}");
            assert_eq!(
                registry::unfollowed(connection).unwrap(),
                unfollowed,
                "{context}"
            );
        }
        let applied = rows(self.applying.connection());
        let stepped = rows(self.stepping.connection());
        for (session, row) in &stepped {
            assert_eq!(&applied[session], row, "{context}");
        }
        // A root listed and archived within one step was archived when the database that took
        // the step whole first met it, so it has no row there.
        for (session, (row, _)) in &applied {
            if !stepped.contains_key(session) {
                assert!(
                    row.parent.is_none() && row.archived_at.is_some(),
                    "{context}: {}",
                    row.name
                );
                self.met.root_met_archived = true;
            }
        }
    }

    /// Change what the node records beside the control plane, the same way on both databases:
    /// a delegation creates a child and a child is archived in a tree the node holds, and the
    /// node follows a registration.
    fn change_local_facts(&mut self) {
        let sessions: Vec<_> = sessions::all(self.stepping.connection())
            .unwrap()
            .into_iter()
            .filter(|row| row.binding.node == self.script.node && row.archived_at.is_none())
            .collect();
        let at = self.script.time();
        if let Some(parent) = self.script.pick(&sessions).cloned()
            && let Ok(name) = parent.name.child(&format!("c{}", self.script.drawn))
        {
            let child = Creation {
                id: self.script.id(),
                name,
                parent: Some(SessionRef {
                    id: parent.id,
                    name: parent.name,
                }),
                created_at: at,
                binding: parent.binding,
                profile: ProfileName::default(),
                working_dir: parent.working_dir,
            };
            for replica in [&mut self.applying, &mut self.stepping] {
                let tx = replica.connection().transaction().unwrap();
                sessions::materialize(&tx, &child).unwrap();
                tx.commit().unwrap();
            }
        }
        let children: Vec<_> = sessions
            .into_iter()
            .filter(|row| row.parent.is_some())
            .collect();
        if self.script.rng.random_bool(0.3)
            && let Some(child) = self.script.pick(&children)
        {
            for replica in [&mut self.applying, &mut self.stepping] {
                let archived = subtree::archive_child(replica.database(), child.id, None, at);
                archived.unwrap().unwrap();
            }
        }
        let unfollowed = self.model.control.registrations().len() - self.followed;
        if unfollowed > 0 && self.script.rng.random_bool(0.6) {
            // A follow goes through any of the registrations that wait, passing those before it.
            let passed = self.script.rng.random_range(1..=unfollowed);
            let registrations =
                self.model.control.registrations()[self.followed..self.followed + passed].to_vec();
            let write = self.follow(&registrations);
            for replica in [&mut self.applying, &mut self.stepping] {
                registry::follow(replica.connection(), &write).unwrap();
                // A node follows forward only.
                registry::follow(replica.connection(), &write).unwrap_err();
            }
            self.followed += passed;
            self.met.followed_past_a_registration |= passed > 1;
        }
    }
}
