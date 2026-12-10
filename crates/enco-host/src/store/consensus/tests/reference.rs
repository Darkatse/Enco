//! The store's control plane against a model kept in memory, over seeded runs of commands.
//!
//! One log goes to two databases of the same node. The first applies every entry, in batches cut
//! at random places; the second takes each step whole, by applying it or by installing a
//! snapshot of the first. After each step both hold what the model holds, break no promise of
//! the Space, and agree on this node's rows. Between steps the node's own facts change, the
//! same way on both, and a database may be closed and opened again.
mod model;
mod script;

use super::*;
use crate::store::{consensus::Entry, registry};
use enco_kernel::{FollowWrite, Replaced};
use enco_space::{CommandBody, Decision, Local, Rejection, SecretRecord, violations};
use machine::{apply, install};
use model::Model;
use openraft::{
    EntryPayload,
    type_config::alias::{EntryPayloadOf, LeaderIdOf},
    vote::RaftLeaderId,
};
use rand::RngExt;
use rusqlite::Connection;
use script::Script;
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
    let (mut founded, _) = Replica::new();
    let founder = Member {
        node,
        name: "mac".parse().unwrap(),
        sealing_key: SealingKey::new("key of mac".into()),
    };
    let found = EntryPayload::Normal(Proposal(Command::found(founder)));
    apply(founded.connection(), node, &[run.entry(1, found)]).unwrap();
    let earlier = machine::snapshot(founded.connection()).unwrap();
    install(
        run.stepping.connection(),
        node,
        &earlier.meta,
        &earlier.snapshot,
    )
    .unwrap_err();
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
    /// A root's archive took a child with it.
    child_archived_with_its_root: bool,
    /// A database met a root already archived, and gave it no row.
    root_met_archived: bool,
    /// A snapshot replaced the registrations under references the node held to them.
    snapshot_under_references: bool,
    /// A database was closed and opened again.
    reopened: bool,
    /// An apply failed at its last write, and left nothing behind.
    failed_apply: bool,
}

impl Met {
    fn all() -> Self {
        Self {
            repeated_command: true,
            rejected_registration: true,
            rejected_secret: true,
            secret_set_after_removal: true,
            child_archived_with_its_root: true,
            root_met_archived: true,
            snapshot_under_references: true,
            reopened: true,
            failed_apply: true,
        }
    }

    fn or(self, other: Self) -> Self {
        Self {
            repeated_command: self.repeated_command || other.repeated_command,
            rejected_registration: self.rejected_registration || other.rejected_registration,
            rejected_secret: self.rejected_secret || other.rejected_secret,
            secret_set_after_removal: self.secret_set_after_removal
                || other.secret_set_after_removal,
            child_archived_with_its_root: self.child_archived_with_its_root
                || other.child_archived_with_its_root,
            root_met_archived: self.root_met_archived || other.root_met_archived,
            snapshot_under_references: self.snapshot_under_references
                || other.snapshot_under_references,
            reopened: self.reopened || other.reopened,
            failed_apply: self.failed_apply || other.failed_apply,
        }
    }
}

/// One database of the node, which a run may close and open again between steps.
struct Replica {
    dir: TempDir,
    database: Option<Database>,
}

impl Replica {
    fn new() -> (Self, NodeId) {
        let dir = tempfile::tempdir().unwrap();
        let (database, node) = store::database::open(&dir.path().join("enco.db")).unwrap();
        let replica = Self {
            dir,
            database: Some(database),
        };
        (replica, node)
    }

    fn connection(&mut self) -> &mut Connection {
        &mut self.database.as_mut().unwrap().connection
    }

    fn reopen(&mut self) {
        // The hold on the database ends with the connection that took it.
        self.database = None;
        let (database, _) = store::database::open(&self.dir.path().join("enco.db")).unwrap();
        self.database = Some(database);
    }

    /// Apply `batch` while the database refuses the last write an apply makes: the apply fails,
    /// and nothing it wrote before that stays.
    fn fail_to_apply(&mut self, node: NodeId, batch: &[Entry]) {
        let connection = self.connection();
        let before = (control::snapshot(connection).unwrap(), rows(connection));
        let position = tables::applied(connection).unwrap();
        connection
            .execute_batch(
                "CREATE TEMP TRIGGER refuse_position BEFORE UPDATE OF applied ON consensus_state
                 BEGIN SELECT RAISE(FAIL, 'refused'); END",
            )
            .unwrap();
        apply(connection, node, batch).unwrap_err();
        connection
            .execute_batch("DROP TRIGGER refuse_position")
            .unwrap();
        let after = (control::snapshot(connection).unwrap(), rows(connection));
        assert_eq!(after, before);
        assert_eq!(tables::applied(connection).unwrap(), position);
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

/// Inputs less their identities, which a child's archive draws afresh on each database.
fn unnamed(events: &[Event]) -> Vec<(&EventSource, &EventBody, DateTime<Utc>)> {
    events
        .iter()
        .map(|event| (&event.source, &event.body, event.received_at))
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
    /// How many registrations the node has followed, and what following them wrote.
    followed: usize,
    references: BTreeMap<PluginId, PluginRecord>,
    configuration: Option<RegistrationId>,
    health: BTreeMap<GenerationId, Health>,
    replaced: BTreeMap<RegistrationId, Replaced>,
    met: Met,
}

impl Run {
    fn new(seed: u64) -> Self {
        let (applying, node) = Replica::new();
        let (stepping, _) = Replica::new();
        Self {
            script: Script::new(seed, node),
            model: Model::new(),
            log: Vec::new(),
            sent: Vec::new(),
            applying,
            stepping,
            followed: 0,
            references: BTreeMap::new(),
            configuration: None,
            health: BTreeMap::new(),
            replaced: BTreeMap::new(),
            met: Met::default(),
        }
    }

    fn step(&mut self, context: &str) {
        let node = self.script.node;
        let first = self.log.len();
        for _ in 0..self.script.rng.random_range(1..=4) {
            let payload = if self.script.rng.random_bool(0.1) {
                EntryPayload::Blank
            } else {
                let command = self.script.command(&self.model, &self.sent);
                let removed = |name| {
                    let secret = self.model.secrets.get(name);
                    secret.is_some_and(|secret: &SecretRecord| secret.sealed.is_none())
                };
                let after_removal = matches!(
                    &command.body,
                    CommandBody::SetSecret { name, .. } if removed(name)
                );
                match self.model.apply(&command) {
                    None => self.met.repeated_command = true,
                    Some(Decision::Rejected {
                        reason: Rejection::NotNext { .. },
                    }) => self.met.rejected_registration = true,
                    Some(Decision::Rejected {
                        reason: Rejection::SealedToOthers,
                    }) => self.met.rejected_secret = true,
                    Some(Decision::SecretSet { .. }) => {
                        self.met.secret_set_after_removal |= after_removal;
                    }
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
                self.applying.fail_to_apply(node, batch);
                self.met.failed_apply = true;
            }
            apply(self.applying.connection(), node, batch).unwrap();
            rest = later;
        }
        if self.script.rng.random_bool(0.5) {
            apply(self.stepping.connection(), node, &self.log[first..]).unwrap();
        } else {
            let taken = machine::snapshot(self.applying.connection()).unwrap();
            install(
                self.stepping.connection(),
                node,
                &taken.meta,
                &taken.snapshot,
            )
            .unwrap();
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

    /// The entry at `index` of the log this node's voter wrote.
    fn entry(&self, index: u64, payload: EntryPayloadOf<TypeConfig>) -> Entry {
        let voter = Voter {
            node: self.script.node,
            joined: 1,
        };
        let leader = LeaderIdOf::<TypeConfig>::new(1, voter);
        Entry {
            log_id: LogId::new(leader, index),
            payload,
        }
    }

    /// Both databases against the model, and against each other.
    fn check(&mut self, context: &str) {
        let exported = self.model.exported();
        let position = self.log.last().map(|entry| entry.log_id.clone());
        let unfollowed = &self.model.registrations[self.followed..];
        let node = self.script.node;
        for replica in [&mut self.applying, &mut self.stepping] {
            let connection = &*replica.connection();
            assert_eq!(
                control::snapshot(connection).unwrap(),
                exported,
                "{context}"
            );
            assert_eq!(tables::applied(connection).unwrap(), position, "{context}");
            let local = Local::new(node, sessions::skeleton(connection).unwrap());
            assert_eq!(violations(&self.model.control, &local), [], "{context}");
            // An archived Session holds the one halt that came with its archive. The halt of
            // a root's archive has the identity every node derives for it.
            for (row, pending) in rows(connection).values() {
                let halts = usize::from(row.archived_at.is_some());
                assert_eq!(pending.len(), halts, "{context}: {}", row.name);
                for event in pending {
                    let EventBody::Halt(halt) = &event.body else {
                        panic!("{context}: {} waits for {:?}", row.name, event.body);
                    };
                    if self.model.roots.contains_key(&halt.root.id) {
                        let derived = EventId::archive_halt(halt.root.id, row.id);
                        assert_eq!(event.id, derived, "{context}: {}", row.name);
                        self.met.child_archived_with_its_root |= halt.root.id != row.id;
                    }
                }
            }
            let read = registry::read(connection).unwrap();
            assert_eq!(read.node.plugins, self.references, "{context}");
            assert_eq!(read.node.configuration, self.configuration, "{context}");
            assert_eq!(read.node.health, self.health, "{context}");
            assert_eq!(read.node.replaced, self.replaced, "{context}");
            assert_eq!(read.intent.registrations.len(), self.followed, "{context}");
            assert_eq!(
                registry::unfollowed(connection).unwrap(),
                unfollowed,
                "{context}"
            );
        }
        let applied = rows(self.applying.connection());
        let stepped = rows(self.stepping.connection());
        for (session, (row, pending)) in &stepped {
            let (applied_row, applied_pending) = &applied[session];
            assert_eq!(applied_row, row, "{context}");
            assert_eq!(unnamed(applied_pending), unnamed(pending), "{context}");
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
    /// a delegation creates a child, a child is archived, and the node follows a registration.
    fn change_local_facts(&mut self) {
        let sessions: Vec<_> = sessions::all(self.stepping.connection())
            .unwrap()
            .into_iter()
            .filter(|row| row.archived_at.is_none())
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
                node: self.script.node,
                profile: ProfileName::default(),
                working_dir: parent.working_dir,
            };
            for replica in [&mut self.applying, &mut self.stepping] {
                let tx = replica.connection().transaction().unwrap();
                sessions::create_child(&tx, &child).unwrap();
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
            let halt = Halt {
                root: SessionRef {
                    id: child.id,
                    name: child.name.clone(),
                },
                by: None,
            };
            for replica in [&mut self.applying, &mut self.stepping] {
                let connection = replica.connection();
                sessions::archive_child(connection, child.id, &EventSource::Cli, &halt, at)
                    .unwrap();
            }
        }
        if self.script.rng.random_bool(0.6)
            && let Some(registration) = self.model.registrations.get(self.followed).cloned()
        {
            let write = self.follow(&registration);
            for replica in [&mut self.applying, &mut self.stepping] {
                registry::follow(replica.connection(), &write).unwrap();
                // A node follows each registration once, in order.
                registry::follow(replica.connection(), &write).unwrap_err();
            }
            self.followed += 1;
        }
    }

    /// The references of a node that runs whatever each registration names: enough to hold a
    /// reference to every kind of row a snapshot replaces under it.
    fn follow(&mut self, registration: &Registration) -> FollowWrite {
        let record = registration.record();
        let mut replaced = Replaced::default();
        let mut plugins = BTreeMap::new();
        for plugin in record.names.keys().chain(record.code.keys()) {
            let reference = self.references.entry(*plugin).or_insert(PluginRecord {
                id: *plugin,
                named_by: None,
                active: None,
                rollback_target: None,
            });
            if record.names.contains_key(plugin) {
                let previous = reference.named_by.replace(record.id);
                replaced.names.insert(*plugin, previous);
            }
            if let Some(code) = record.code.get(plugin) {
                reference.rollback_target = reference.active;
                reference.active = Some(PluginActivation::registered(record.id, *code));
            }
            plugins.insert(*plugin, reference.clone());
        }
        let configuration = registration.configuration().is_some();
        if configuration {
            replaced.configuration = self.configuration.replace(record.id);
        }
        let trials: Vec<_> = registration
            .generations()
            .iter()
            .map(|generation| generation.id)
            .collect();
        self.health
            .extend(trials.iter().map(|trial| (*trial, Health::Trial)));
        self.replaced.insert(record.id, replaced.clone());
        FollowWrite {
            registration: record.id,
            plugins: plugins.into_values().collect(),
            trials,
            configuration,
            replaced,
        }
    }
}
