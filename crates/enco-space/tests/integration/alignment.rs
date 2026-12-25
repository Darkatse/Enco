//! How a node's Sessions follow the control plane.
#![expect(clippy::unwrap_used, reason = "test helpers fail by panicking")]
use crate::support::*;
use enco_core::{Archive, Event, EventBody, EventSource, Halt, SessionRef};
use enco_space::{
    Control, NodeSession, NodeSessions, RootRecord, SPACE_VERSION, Violation, align, violations,
};

const HERE: u32 = 100;
const ELSEWHERE: u32 = 101;

fn root_record(session: u32, name: &str, node: u32, archived: Option<i64>) -> RootRecord {
    RootRecord {
        root: root(session, name, id(node)),
        archived_at: archived.map(at),
    }
}

fn control(roots: impl IntoIterator<Item = RootRecord>) -> Control {
    let writes = Control::founded_writes(SPACE_VERSION, [voting(founder())], roots, [], []);
    Control::from_writes(writes).unwrap()
}

/// How far a Session's row has come in its archive.
#[derive(Clone, Copy)]
enum Row {
    /// No child's archive took it, and it has no halt of an archive.
    Plain,
    /// It was given the halt of its root's archive.
    Halted,
    /// The archive of a child took it and gave it its halt.
    Archived,
}

/// This node's Sessions: each with the root of its tree, its parent and its row.
fn node_sessions(rows: impl IntoIterator<Item = (u32, u32, Option<u32>, Row)>) -> NodeSessions {
    rows.into_iter()
        .map(|(session, root, parent, row)| {
            let entry = NodeSession {
                root: id(root),
                parent: parent.map(id),
                archived_with_child: matches!(row, Row::Archived),
                has_archive_halt: !matches!(row, Row::Plain),
            };
            (id(session), entry)
        })
        .collect()
}

/// The halts that the archive of the root `top`, called `name`, brings `sessions`.
fn halts<const N: usize>(top: u32, name: &str, seconds: i64, sessions: [u32; N]) -> Vec<Event> {
    let archive = Archive {
        top: SessionRef {
            id: id(top),
            name: name.parse().unwrap(),
        },
        by: None,
        at: at(seconds),
    };
    sessions.map(|session| archive.halt(id(session))).into()
}

/// The node that holds an archived root halts every Session of the tree that has no halt of an
/// archive yet, and no other.
#[test]
fn the_archive_of_a_root_halts_each_session_of_its_tree_once() {
    let control = control([
        root_record(10, "main", HERE, Some(7)),
        root_record(20, "other", HERE, None),
        root_record(30, "theirs", ELSEWHERE, Some(7)),
    ]);
    // 10 ─┬─ 11 ─── 13
    //     ├─ 12 (archived earlier, with 14 under it)
    //     └─ 15 (halted already)
    let sessions = node_sessions([
        (10, 10, None, Row::Plain),
        (11, 10, Some(10), Row::Plain),
        (12, 10, Some(10), Row::Archived),
        (13, 10, Some(11), Row::Plain),
        (14, 10, Some(12), Row::Archived),
        (15, 10, Some(10), Row::Halted),
        (20, 20, None, Row::Plain),
        (21, 20, Some(20), Row::Plain),
        (30, 30, None, Row::Plain),
        (31, 30, Some(30), Row::Plain),
    ]);
    let writes = align(&control, id(HERE), &sessions);
    assert_eq!(writes.roots, []);
    assert_eq!(writes.halts, halts(10, "main", 7, [10, 11, 13]));
    assert_eq!(
        violations(&control, id(HERE), &sessions),
        [10, 11, 13].map(|session| Violation::ArchivedWithoutHalt {
            session: id(session)
        })
    );
}

/// Every halt an archive brings says who asked for it, and comes from whoever recorded it: the
/// control plane for a root, the parent for a child.
#[test]
fn the_halts_of_an_archive_come_from_whoever_recorded_it() {
    let main = SessionRef {
        id: id(10),
        name: "main".parse().unwrap(),
    };
    let child = SessionRef {
        id: id(11),
        name: "main/research".parse().unwrap(),
    };
    for (top, by, source) in [
        (&main, None, EventSource::ControlPlane),
        (&child, None, EventSource::Parent),
        (&child, Some(main.clone()), EventSource::Parent),
    ] {
        let archive = Archive {
            top: top.clone(),
            by: by.clone(),
            at: at(7),
        };
        let halts = [top.id, id(12)].map(|session| archive.halt(session));
        assert_eq!(
            halts.each_ref().map(|halt| &halt.source),
            [&source, &EventSource::Parent]
        );
        let body = EventBody::Halt(Halt {
            root: top.clone(),
            by,
        });
        assert!(halts.iter().all(|halt| halt.body == body));
    }
}

/// The archive of a root frees its name as soon as the control plane records it: the root that
/// takes the name gets its row beside the rows of the archived tree, whichever identity is
/// smaller.
#[test]
fn a_root_gets_a_row_under_a_name_the_archive_of_another_frees() {
    let control = control([
        root_record(10, "main", HERE, None),
        root_record(20, "main", HERE, Some(7)),
    ]);
    let sessions = node_sessions([(20, 20, None, Row::Plain), (21, 20, Some(20), Row::Plain)]);
    let writes = align(&control, id(HERE), &sessions);
    assert_eq!(writes.roots, [root(10, "main", id(HERE))]);
    assert_eq!(writes.halts, halts(20, "main", 7, [20, 21]));
}

/// Every node has a row for every unarchived root, whichever node holds it.
#[test]
fn every_unarchived_root_gets_a_row() {
    let control = control([
        root_record(10, "main", HERE, None),
        root_record(11, "gone", HERE, Some(9)),
        root_record(12, "theirs", ELSEWHERE, None),
        root_record(13, "theirs-too", ELSEWHERE, Some(9)),
    ]);
    let empty = node_sessions([]);
    assert_eq!(
        violations(&control, id(HERE), &empty),
        [10, 12].map(|root| Violation::Unmaterialized { root: id(root) })
    );
    let writes = align(&control, id(HERE), &empty);
    let roots = [
        root(10, "main", id(HERE)),
        root(12, "theirs", id(ELSEWHERE)),
    ];
    assert_eq!(writes.roots, roots);
    assert_eq!(writes.halts, []);
}

#[test]
fn rows_that_fit_no_tree_are_violations() {
    let control = control([
        root_record(10, "main", HERE, None),
        root_record(40, "other", HERE, None),
    ]);
    let sessions = node_sessions([
        (10, 10, None, Row::Plain),
        (11, 10, Some(10), Row::Archived),
        (12, 10, Some(11), Row::Plain),
        (30, 30, None, Row::Plain),
        (40, 40, Some(30), Row::Plain),
    ]);
    assert_eq!(
        violations(&control, id(HERE), &sessions),
        [
            Violation::RootUnderParent {
                root: id(40),
                parent: id(30),
            },
            Violation::UnarchivedUnder {
                session: id(12),
                parent: id(11),
            },
            Violation::Unlisted { root: id(30) },
        ]
    );
}
