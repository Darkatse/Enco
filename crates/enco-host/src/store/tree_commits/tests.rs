//! A copy of a tree against its holder, over seeded runs of what the Sessions of the tree do.
//!
//! The holder's database takes each commit as an actor makes it, and the copy's takes what the
//! holder's then has of the tree, one commit at a time. After each, the copy has the Logs and
//! rows the holder had after it. The archive of the root reaches the copy before any one of the
//! commits, or after them all: the control plane and the tree reach a node on their own.
mod fork;
mod holder;

use super::*;
use crate::store::{
    accept, commit, control, copies, database, database::Database, forks, roots, subtree,
};
use enco_kernel::{Accepted, Commit, CommitOutcome};
use enco_space::{Command, CommandBody, Control, Root, violations};
use rand::{RngExt, SeedableRng, rngs::StdRng, seq::IndexedRandom};
use rusqlite::types::Value;
use tempfile::TempDir;

const SEEDS: u64 = 16;
const STEPS: usize = 40;

/// Every row of one tree, table by table, as its commits leave them.
type Rows = [Vec<Vec<Value>>; 4];

/// One node's database, with the control plane as it applied it.
struct Node {
    _dir: TempDir,
    id: NodeId,
    database: Database,
    lease: OwnLease,
    record: Control,
    /// The tree this node commits to, by its root, and its rows after each commit it made.
    root: SessionId,
    made: Vec<Rows>,
}

impl Node {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut database = database::open(&dir.path().join("enco.db")).unwrap();
        let record = control::load(&mut database.connection).unwrap();
        Self {
            _dir: dir,
            id: database.node,
            database,
            lease: OwnLease::just_confirmed(),
            record,
            root: SessionId::new(),
            made: Vec::new(),
        }
    }

    /// Apply `command`, as the replica does.
    fn decide(&mut self, command: &Command) {
        let mut tx = self.database.session_transaction().unwrap();
        control::apply(&tx, &mut self.record, &[command]).unwrap();
        roots::align(&mut tx, &self.record).unwrap();
        tx.commit().unwrap();
    }

    fn connection(&self) -> &Connection {
        &self.database.connection
    }

    /// The rows of the tree of `root`.
    fn rows(&self, root: SessionId) -> Rows {
        [
            "SELECT * FROM sessions WHERE root=?1 ORDER BY id",
            "SELECT * FROM schedules
             WHERE session_id IN (SELECT id FROM sessions WHERE root=?1) ORDER BY id",
            "SELECT * FROM log
             WHERE session_id IN (SELECT id FROM sessions WHERE root=?1)
             ORDER BY session_id,epoch,seq",
            "SELECT * FROM tree_commits WHERE root=?1 ORDER BY epoch,number",
        ]
        .map(|sql| {
            let mut query = self.connection().prepare(sql).unwrap();
            let columns = query.column_count();
            query
                .query_map([root.to_string()], |row| {
                    (0..columns).map(|column| row.get(column)).collect()
                })
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap()
        })
    }

    /// Every Session in its committed view and in identity order, archived ones included.
    fn sessions(&self) -> Vec<SessionRecord> {
        let mut sessions = sessions::all(self.connection()).unwrap();
        sessions.sort_by_key(|session| session.id);
        sessions
    }

    /// Commit `body` to the Log of `session`, as its actor does.
    fn append(&mut self, session: SessionId, body: EntryBody) {
        let last = log::log_before(self.connection(), session, None, 1).unwrap();
        let held = sessions::recorded(self.connection(), session).unwrap();
        let entry = Entry {
            pos: LogPos {
                epoch: held.binding.epoch,
                seq: Seq(last.last().map_or(1, |entry| entry.pos.seq.0 + 1)),
            },
            at: Utc::now(),
            body,
        };
        let appended = Commit {
            entries: vec![entry],
            plan: None,
            deliveries: Vec::new(),
        };
        let committed = commit::commit(&mut self.database, &self.lease, session, &appended, None);
        assert!(matches!(committed.unwrap(), CommitOutcome::Committed));
        self.made.push(self.rows(self.root));
    }

    /// Archive the child `session` for its parent, as the parent's call does.
    fn archive(&mut self, session: &SessionRecord) {
        let by = session.parent.clone();
        let database = &mut self.database;
        let archived = subtree::archive_child(database, &self.lease, session.id, by, Utc::now());
        archived.unwrap().unwrap();
        self.made.push(self.rows(self.root));
    }

    /// Have `session` accept an input from the owner and take it at once.
    fn consume(&mut self, session: SessionId, body: EventBody) {
        let event = Event {
            id: EventId::new(),
            session,
            source: EventSource::Cli,
            body,
            received_at: Utc::now(),
        };
        accept::accept(&mut self.database, std::slice::from_ref(&event), None).unwrap();
        self.append(session, EntryBody::EventConsumed { event });
    }

    /// Have each archived Session with a halt waiting take it.
    fn take_halts(&mut self) {
        for session in self.sessions() {
            for event in sessions::pending(self.connection(), session.id).unwrap() {
                self.append(session.id, EntryBody::EventConsumed { event });
            }
        }
    }
}

/// A settled call that did `action`.
fn settled(action: CallAction) -> EntryBody {
    EntryBody::ToolCallSettled {
        call: CallId::new(),
        result: StoredOutcome {
            outcome: Settlement::Ok,
            content: "done".into(),
            full: None,
            images: Vec::new(),
            outgoing: None,
            background: None,
        },
        action: Some(action),
    }
}

/// The settled call with which `parent` creates a child called `name` under it; none when a name
/// cannot be so long.
fn created(parent: &SessionRecord, name: &str) -> Option<EntryBody> {
    let creation = Creation {
        id: SessionId::new(),
        name: parent.name.child(name).ok()?,
        parent: Some(parent.reference()),
        created_at: Utc::now(),
        binding: parent.binding,
        profile: parent.profile.clone(),
        working_dir: parent.working_dir.clone(),
    };
    let delegated = Delegated {
        target: DelegationTarget::Created(creation),
        event: EventId::new(),
    };
    Some(settled(CallAction::Delegated(delegated)))
}

/// The settled call that sets the schedule `id`, due every hour.
fn scheduled(id: ScheduleId) -> EntryBody {
    settled(CallAction::Schedule(ScheduleChange::Created {
        id,
        rule: ScheduleRule::Cron {
            expr: "0 * * * *".into(),
            timezone: None,
        },
        message: "look again".into(),
        created_at: Utc::now(),
    }))
}

/// Have some unarchived Session of the tree `holder` commits to do one thing drawn from `rng`:
/// change itself, make a schedule, create a child under one of two names, so that names are used
/// again, or be archived, when it is a child, at times without taking its halt yet.
fn act(holder: &mut Node, rng: &mut StdRng) {
    let unarchived: Vec<_> = holder
        .sessions()
        .into_iter()
        .filter(|session| session.archived_at.is_none())
        .collect();
    let session = unarchived.choose(rng).unwrap();
    match rng.random_range(0..5) {
        0 => holder.consume(
            session.id,
            EventBody::SetProfile {
                profile: format!("profile-{}", rng.random_range(0..9))
                    .parse()
                    .unwrap(),
            },
        ),
        1 => holder.append(session.id, scheduled(ScheduleId::new())),
        2 | 3 => {
            let name = ["left", "right"].choose(rng).unwrap();
            let full = format!("{}/{name}", session.name);
            let taken = unarchived.iter().any(|other| other.name.as_str() == full);
            if let Some(created) = created(session, name).filter(|_| !taken) {
                holder.append(session.id, created);
            }
        }
        _ if session.parent.is_some() => {
            holder.archive(session);
            if rng.random_bool(0.5) {
                holder.take_halts();
            }
        }
        _ => {}
    }
}

/// The record of `node`, with keys that are text the store does not read.
fn member(node: NodeId, name: &str) -> Member {
    Member {
        node,
        name: name.parse().unwrap(),
        kind: MemberKind::full(SealingKey::new("key".into())),
        identity_key: IdentityKey::new("identity key".into()),
        endpoint: EndpointId::new("endpoint".into()),
        addresses: Addresses::new([]).unwrap(),
        relay: None,
    }
}

/// The commands that found the Space with `holder` and have `copy` join it.
fn members(holder: &Node, copy: &Node) -> [Command; 2] {
    let joined = CommandBody::Join {
        member: member(copy.id, "vps"),
        secrets: Default::default(),
    };
    [
        Command::found(member(holder.id, "mac")),
        Command {
            id: CommandId::new(),
            body: joined,
        },
    ]
}

/// A command that creates the root `main` to run on `node`, and the root's identity.
fn create(node: NodeId) -> (SessionId, Command) {
    let id = SessionId::new();
    let creation = Creation {
        id,
        name: MAIN_SESSION.parse().unwrap(),
        parent: None,
        created_at: Utc::now(),
        binding: Binding::first(node),
        profile: ProfileName::default(),
        working_dir: WorkingDir::new(node, "/work".into()).unwrap(),
    };
    let body = CommandBody::CreateRoot {
        root: Root::try_from(creation).unwrap(),
        if_taken: IfTaken::Reuse,
    };
    let command = Command {
        id: CommandId::new(),
        body,
    };
    (id, command)
}

impl Node {
    /// Where this node's copy of the tree of `root` ends, as it asks for what follows.
    fn end(&self, root: SessionId) -> TreeEnd {
        let row = sessions::recorded(self.connection(), root).unwrap();
        TreeEnd {
            root,
            hold: row.binding.epoch,
            last: last(self.connection(), root).unwrap(),
        }
    }

    /// Do what this node does as it is `told` of a commit to the tree of `root`; with a fork to
    /// cut, it gives the root `notice`.
    fn hear(&mut self, root: SessionId, told: &ToldCommit, notice: Option<Event>) {
        let node = self.id;
        let due = copies::due(self.connection(), node, root, told).unwrap();
        let mut tx = self.database.session_transaction().unwrap();
        let done = copies::carry_out_in(&mut tx, node, root, &due, told, notice);
        assert!(done.unwrap());
        tx.commit().unwrap();
    }

    /// Hear the next thing `holder` has to tell of the tree of `root`; whether there was one.
    fn follow(&mut self, holder: &Node, root: SessionId) -> bool {
        let told = next(holder.connection(), self.end(root)).unwrap();
        if let Some(told) = &told {
            self.hear(root, told, None);
        }
        told.is_some()
    }
}

/// Have `copy` take what follows its copy of the tree of `root` from what `holder` has of it.
fn take_next(copy: &mut Node, holder: &Node, root: SessionId) {
    assert!(copy.follow(holder, root), "nothing follows");
}

#[test]
fn a_copy_is_at_each_commit_what_its_holder_was() {
    let play = |seed| {
        let mut rng = StdRng::seed_from_u64(seed);
        let (mut holder, mut copy) = (Node::new(), Node::new());
        let (root, listed) = create(holder.id);
        holder.root = root;
        for command in members(&holder, &copy).into_iter().chain([listed]) {
            holder.decide(&command);
            copy.decide(&command);
        }
        for _ in 0..STEPS {
            act(&mut holder, &mut rng);
        }
        // The root is archived with what is left of the tree, and another takes its name.
        let archive = Command {
            id: CommandId::new(),
            body: CommandBody::ArchiveRoot {
                root,
                at: Utc::now(),
            },
        };
        holder.decide(&archive);
        holder.take_halts();
        let commits = holder.made.len();
        let (again, listed) = create(holder.id);
        holder.decide(&listed);
        let session = sessions::recorded(holder.connection(), again).unwrap();
        holder.append(again, created(&session, "left").unwrap());

        let archived_before = rng.random_range(0..=commits);
        for commit in 0..=commits {
            if commit == archived_before {
                copy.decide(&archive);
                copy.decide(&listed);
                take_next(&mut copy, &holder, again);
            }
            if commit < commits {
                let end = copy.end(root);
                assert!(
                    unfinished(copy.connection(), holder.id)
                        .unwrap()
                        .contains(&end)
                );
                take_next(&mut copy, &holder, root);
                assert!(
                    copy.rows(root) == holder.made[commit],
                    "seed {seed}, commit {commit}"
                );
            }
        }
        // The copy holds every Session as its holder does, and no more follows in the first tree.
        assert_eq!(copy.sessions(), holder.sessions(), "seed {seed}");
        assert_eq!(next(holder.connection(), copy.end(root)).unwrap(), None);
        let unfinished = unfinished(copy.connection(), holder.id).unwrap();
        assert!(unfinished.iter().map(|copy| copy.root).eq([again]));
        for node in [&holder, &copy] {
            let sessions = sessions::node_sessions(node.connection()).unwrap();
            assert_eq!(
                violations(&node.record, node.id, &sessions),
                [],
                "seed {seed}"
            );
        }
    };
    std::thread::scope(|scope| {
        for seed in 0..SEEDS {
            scope.spawn(move || play(seed));
        }
    });
}

/// A commit that others come before changes nothing, and neither does one the copy has already.
#[test]
fn a_copy_takes_each_commit_once_and_in_order() {
    let (mut holder, mut copy) = (Node::new(), Node::new());
    let (root, listed) = create(holder.id);
    for command in members(&holder, &copy).into_iter().chain([listed]) {
        holder.decide(&command);
        copy.decide(&command);
    }
    holder.root = root;
    for name in ["first", "second"] {
        let profile = name.parse().unwrap();
        holder.consume(root, EventBody::SetProfile { profile });
    }
    let mut end = copy.end(root);
    let mut told = || {
        let told = next(holder.connection(), end).unwrap().unwrap();
        end.last = Some(told.commit.pos);
        told
    };
    let (first, second) = (told(), told());
    assert_eq!(second.previous, Some(first.commit.pos));
    let mut hear = |told: &ToldCommit| {
        copy.hear(root, told, None);
        copy.rows(root)
    };
    assert!(hear(&second).last().unwrap().is_empty());
    let taken = hear(&first);
    assert!(hear(&first) == taken);
    let taken = hear(&second);
    for again in [&first, &second] {
        assert!(hear(again) == taken);
    }
}
