//! How a node's rows follow the control plane.
#![expect(clippy::unwrap_used, reason = "test helpers fail by panicking")]
use crate::support::*;
use enco_core::{NodeId, SessionId, SessionRef};
use enco_space::{
    ArchivedWithRoot, Control, Listing, Local, LocalWrite, Row, Violation, align, violations,
};

const HERE: u32 = 100;
const ELSEWHERE: u32 = 101;

fn listing(session: u32, name: &str, node: u32, archived: Option<i64>) -> Listing {
    Listing {
        root: root(session, name, id(node)),
        archived_at: archived.map(at),
    }
}

fn control(roots: impl IntoIterator<Item = Listing>) -> Control {
    Control::founded([founder().node], roots, None, [], [])
}

/// This node's rows: each Session with its parent and whether its row is archived.
fn local(rows: impl IntoIterator<Item = (u32, Option<u32>, bool)>) -> Local {
    let here: NodeId = id(HERE);
    Local::new(
        here,
        rows.into_iter().map(|(session, parent, archived)| {
            (
                id::<SessionId>(session),
                Row {
                    parent: parent.map(id),
                    archived,
                },
            )
        }),
    )
}

fn archive(session: u32, root: u32, name: &str, seconds: i64) -> LocalWrite {
    LocalWrite::Archive(ArchivedWithRoot {
        session: id(session),
        root: SessionRef {
            id: id(root),
            name: name.parse().unwrap(),
        },
        at: at(seconds),
    })
}

fn materialize(session: u32, name: &str) -> LocalWrite {
    LocalWrite::Materialize(root(session, name, id(HERE)))
}

#[test]
fn an_archived_root_takes_its_unarchived_subtree_depth_first() {
    let control = control([
        listing(10, "main", HERE, Some(7)),
        listing(20, "other", HERE, None),
    ]);
    // 10 ─┬─ 11 ─── 13
    //     ├─ 12 (archived earlier, with 14 under it)
    //     └─ 15
    let local = local([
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
        align(&control, &local),
        [
            archive(10, 10, "main", 7),
            archive(11, 10, "main", 7),
            archive(13, 10, "main", 7),
            archive(15, 10, "main", 7),
        ]
    );
    assert_eq!(
        violations(&control, &local),
        [Violation::ArchiveNotFollowed { root: id(10) }]
    );
}

/// The root that takes a released name may have the smaller identity: identities do not order
/// what happened. Its row still comes after the archive that frees the name.
#[test]
fn a_name_is_released_before_another_root_gets_a_row_under_it() {
    let control = control([
        listing(10, "main", HERE, None),
        listing(20, "main", HERE, Some(7)),
    ]);
    let local = local([(20, None, false), (21, Some(20), false)]);
    assert_eq!(
        align(&control, &local),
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
        listing(10, "main", HERE, None),
        listing(11, "gone", HERE, Some(9)),
        listing(12, "theirs", ELSEWHERE, None),
        listing(13, "theirs-too", ELSEWHERE, Some(9)),
    ]);
    let empty = local([]);
    assert_eq!(
        violations(&control, &empty),
        [Violation::Unmaterialized { root: id(10) }]
    );
    assert_eq!(align(&control, &empty), [materialize(10, "main")]);
}

#[test]
fn rows_the_control_plane_does_not_account_for_are_violations() {
    let control = control([
        listing(10, "main", HERE, None),
        listing(40, "other", HERE, None),
    ]);
    let local = local([
        (10, None, true),
        (11, Some(10), false),
        (30, None, false),
        (40, Some(30), false),
    ]);
    assert_eq!(
        violations(&control, &local),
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
