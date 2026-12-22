//! How a node's Sessions follow the control plane.
#![expect(clippy::unwrap_used, reason = "test helpers fail by panicking")]
use crate::support::*;
use enco_core::{NodeId, SessionId, SessionRef};
use enco_space::{
    ArchivedWithRoot, Control, NodeSession, NodeSessionWrite, NodeSessions, RootRecord,
    SPACE_VERSION, Violation, align, violations,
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

/// This node's Sessions: each Session with its parent and whether it is archived.
fn node_sessions(rows: impl IntoIterator<Item = (u32, Option<u32>, bool)>) -> NodeSessions {
    let here: NodeId = id(HERE);
    NodeSessions::new(
        here,
        rows.into_iter().map(|(session, parent, archived)| {
            (
                id::<SessionId>(session),
                NodeSession {
                    parent: parent.map(id),
                    archived,
                },
            )
        }),
    )
}

fn archive(session: u32, root: u32, name: &str, seconds: i64) -> NodeSessionWrite {
    NodeSessionWrite::Archive(ArchivedWithRoot {
        session: id(session),
        root: SessionRef {
            id: id(root),
            name: name.parse().unwrap(),
        },
        at: at(seconds),
    })
}

fn materialize(session: u32, name: &str) -> NodeSessionWrite {
    NodeSessionWrite::Materialize(root(session, name, id(HERE)))
}

#[test]
fn an_archived_root_takes_its_unarchived_subtree_depth_first() {
    let control = control([
        root_record(10, "main", HERE, Some(7)),
        root_record(20, "other", HERE, None),
    ]);
    // 10 ─┬─ 11 ─── 13
    //     ├─ 12 (archived earlier, with 14 under it)
    //     └─ 15
    let sessions = node_sessions([
        (10, None, false),
        (11, Some(10), false),
        (12, Some(10), true),
        (13, Some(11), false),
        (14, Some(12), true),
        (15, Some(10), false),
        (20, None, false),
        (21, Some(20), false),
    ]);
    assert_eq!(
        align(&control, &sessions),
        [
            archive(10, 10, "main", 7),
            archive(11, 10, "main", 7),
            archive(13, 10, "main", 7),
            archive(15, 10, "main", 7),
        ]
    );
    assert_eq!(
        violations(&control, &sessions),
        [Violation::ArchiveNotFollowed { root: id(10) }]
    );
}

/// The root that takes a released name may have the smaller identity: identities do not order
/// what happened. Its row still comes after the archive that frees the name.
#[test]
fn a_name_is_released_before_another_root_gets_a_row_under_it() {
    let control = control([
        root_record(10, "main", HERE, None),
        root_record(20, "main", HERE, Some(7)),
    ]);
    let sessions = node_sessions([(20, None, false), (21, Some(20), false)]);
    assert_eq!(
        align(&control, &sessions),
        [
            archive(20, 20, "main", 7),
            archive(21, 20, "main", 7),
            materialize(10, "main"),
        ]
    );
}

#[test]
fn only_an_unarchived_root_created_to_run_here_gets_a_row() {
    let control = control([
        root_record(10, "main", HERE, None),
        root_record(11, "gone", HERE, Some(9)),
        root_record(12, "theirs", ELSEWHERE, None),
        root_record(13, "theirs-too", ELSEWHERE, Some(9)),
    ]);
    let empty = node_sessions([]);
    assert_eq!(
        violations(&control, &empty),
        [Violation::Unmaterialized { root: id(10) }]
    );
    assert_eq!(align(&control, &empty), [materialize(10, "main")]);
}

#[test]
fn rows_the_control_plane_does_not_account_for_are_violations() {
    let control = control([
        root_record(10, "main", HERE, None),
        root_record(40, "other", HERE, None),
    ]);
    let sessions = node_sessions([
        (10, None, true),
        (11, Some(10), false),
        (30, None, false),
        (40, Some(30), false),
    ]);
    assert_eq!(
        violations(&control, &sessions),
        [
            Violation::ArchivedWithoutRecord { root: id(10) },
            Violation::RootUnderParent {
                root: id(40),
                parent: id(30),
            },
            Violation::UnarchivedUnder {
                session: id(11),
                parent: id(10),
            },
            Violation::Unlisted { root: id(30) },
        ]
    );
}
