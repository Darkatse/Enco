//! A copy of a tree against its holder, over seeded runs of what the Sessions of the tree do.
//!
//! The holder's database takes each commit as an actor makes it, and the copy's takes what the
//! holder's then has of the tree, one commit at a time. After each, the copy has the Logs and
//! rows the holder had after it. The archive of the root reaches the copy before any one of the
//! commits, or after them all: the control plane and the tree reach a node on their own.
use super::*;
use crate::store::{accept, commit, control, database, database::Database, roots, subtree};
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
        let entry = Entry {
            pos: LogPos {
                epoch: Epoch(1),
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
        let committed = commit::commit(&mut self.database, session, appended, None);
        assert!(matches!(committed.unwrap(), CommitOutcome::Committed));
        self.made.push(self.rows(self.root));
    }

    /// Archive the child `session` for its parent, as the parent's call does.
    fn archive(&mut self, session: &SessionRecord) {
        let by = session.parent.clone();
        let database = &mut self.database;
        let archived = subtree::archive_child(database, session.id, by, Utc::now());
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

/// A settled call that did `delegated` or `schedule`.
fn settled(delegated: Option<Delegated>, schedule: Option<ScheduleChange>) -> EntryBody {
    EntryBody::ToolCallSettled {
        call: CallId::new(),
        outcome: Settlement::Ok,
        content: "done".into(),
        full: None,
        images: Vec::new(),
        outgoing: None,
        delegated,
        schedule,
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
        node: parent.binding.node,
        profile: parent.profile.clone(),
        working_dir: parent.working_dir.clone(),
    };
    let delegated = Delegated {
        target: DelegationTarget::Created(creation),
        event: EventId::new(),
    };
    Some(settled(Some(delegated), None))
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
        1 => {
            let created = ScheduleChange::Created {
                id: ScheduleId::new(),
                rule: ScheduleRule::Cron {
                    expr: "0 * * * *".into(),
                    timezone: None,
                },
                message: "look again".into(),
                created_at: Utc::now(),
            };
            holder.append(session.id, settled(None, Some(created)));
        }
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
        sealing_key: SealingKey::new("key".into()),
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
        node,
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

/// Have `copy` take what follows its copy of the tree of `root` from what `holder` has of it.
fn take_next(copy: &mut Node, holder: &Node, root: SessionId) -> Result<(), StoreError> {
    let end = last(copy.connection(), root).unwrap();
    let commit = next(holder.connection(), root, end).unwrap().unwrap();
    let mut tx = copy.database.session_transaction().unwrap();
    super::copy(&mut tx, root, &commit)?;
    tx.commit()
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
                take_next(&mut copy, &holder, again).unwrap();
            }
            if commit < commits {
                let end = CopyEnd {
                    root,
                    last: last(copy.connection(), root).unwrap(),
                };
                assert!(
                    unfinished(copy.connection(), holder.id)
                        .unwrap()
                        .contains(&end)
                );
                take_next(&mut copy, &holder, root).unwrap();
                assert!(
                    copy.rows(root) == holder.made[commit],
                    "seed {seed}, commit {commit}"
                );
            }
        }
        // The copy holds every Session as its holder does, and no more follows in the first tree.
        assert_eq!(copy.sessions(), holder.sessions(), "seed {seed}");
        let end = last(copy.connection(), root).unwrap();
        assert_eq!(next(holder.connection(), root, end).unwrap(), None);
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

/// A commit that leaves a gap, or that the copy has already, is not taken.
#[test]
fn a_copy_takes_only_the_commit_that_follows_its_last() {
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
    let first = next(holder.connection(), root, None).unwrap().unwrap();
    let second = next(holder.connection(), root, Some(first.pos))
        .unwrap()
        .unwrap();
    let mut take = |commit: &TreeCommit| {
        let mut tx = copy.database.session_transaction().unwrap();
        super::copy(&mut tx, root, commit)?;
        tx.commit()
    };
    take(&second).unwrap_err();
    take(&first).unwrap();
    take(&first).unwrap_err();
    take(&second).unwrap();
}

/// A halt accepted where the tree is not held goes to the top of its subtree alone. The node that
/// holds the tree gives it to every Session under the top as it accepts it, also to one the other
/// node has not heard of, and once however often it is handed over.
#[test]
fn a_halt_is_passed_down_only_where_the_tree_is_held() {
    let (mut holder, mut copy) = (Node::new(), Node::new());
    let (root, listed) = create(holder.id);
    for command in members(&holder, &copy).into_iter().chain([listed]) {
        holder.decide(&command);
        copy.decide(&command);
    }
    holder.root = root;
    let main = sessions::recorded(holder.connection(), root).unwrap();
    holder.append(root, created(&main, "left").unwrap());
    take_next(&mut copy, &holder, root).unwrap();
    holder.append(root, created(&main, "right").unwrap());

    let halt = Event {
        id: EventId::new(),
        session: root,
        source: EventSource::Cli,
        body: EventBody::Halt(Halt {
            root: main.reference(),
            by: None,
        }),
        received_at: Utc::now(),
    };
    let accept = |node: &mut Node| {
        let accepted = accept::accept(&mut node.database, std::slice::from_ref(&halt), None);
        accepted.unwrap()[0]
    };
    let halted = |node: &Node| subtree::halted(node.connection(), root, halt.id).unwrap();
    assert_eq!(accept(&mut copy), Accepted::New);
    assert_eq!(halted(&copy), [main.reference()]);
    let waiting = |node: &Node, member: NodeId| {
        accept::waiting_inputs(node.connection(), member, root, None).unwrap()
    };
    assert_eq!(waiting(&copy, holder.id), [(1, halt.clone())]);
    for accepted in [Accepted::New, Accepted::Duplicate] {
        assert_eq!(accept(&mut holder), accepted);
        let tree = holder.sessions();
        assert_eq!(halted(&holder).len(), 3);
        assert_eq!(tree.len(), 3);
        for session in tree {
            let pending = sessions::pending(holder.connection(), session.id).unwrap();
            assert_eq!(pending.len(), 1, "{}", session.name);
        }
    }
    // Those on the node that holds the tree wait for no other.
    assert_eq!(waiting(&holder, copy.id), []);
    // What the copy sees consumed waits there no more.
    holder.take_halts();
    let left = |copy: &Node| last(copy.connection(), root).unwrap();
    while next(holder.connection(), root, left(&copy))
        .unwrap()
        .is_some()
    {
        take_next(&mut copy, &holder, root).unwrap();
    }
    assert_eq!(waiting(&copy, holder.id), []);
    assert_eq!(copy.sessions(), holder.sessions());
}
