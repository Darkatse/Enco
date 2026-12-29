//! Which absences the roots on this node have heard of, so that each hears once that a node is
//! back.
use super::{BackendResult, StoreError, accept, control, control::members, rows, sessions};
use enco_core::*;
use enco_space::HolderChange;
use rusqlite::Connection;
use std::collections::{BTreeMap, BTreeSet};

/// The absences that the unarchived roots held by `node`, whose store this is, have heard of: each
/// root with the latest one of each node.
///
/// A root heard of one when its tree was taken over for it, and `main` when it was told of it.
pub(super) fn absences(
    connection: &Connection,
    node: NodeId,
    main: Option<SessionId>,
) -> Result<Vec<(SessionRecord, AbsenceId)>, StoreError> {
    let mut roots = taken_over_for_any(connection)?;
    roots.extend(main);
    let mut heard = Vec::new();
    for root in roots {
        let Some(root) = sessions::get(connection, root)? else {
            continue;
        };
        if root.binding.node != node || root.archived_at.is_some() {
            continue;
        }
        let mut absences = taken_over_for(connection, root.id)?;
        if main == Some(root.id) {
            absences.extend(told_of(connection, root.id)?);
        }
        // In order, so the last of each node is its latest.
        absences.sort_unstable();
        let latest: BTreeMap<_, _> = absences.into_iter().map(|one| (one.node, one)).collect();
        heard.extend(latest.into_values().map(|absence| (root.clone(), absence)));
    }
    Ok(heard)
}

/// The roots whose trees were ever taken over for an absence.
fn taken_over_for_any(connection: &Connection) -> Result<BTreeSet<SessionId>, StoreError> {
    connection
        .prepare(
            "SELECT DISTINCT root FROM holder_changes
             WHERE json_extract(cause, '$.by.kind') = 'absence'",
        )
        .backend()?
        .query_map([], |row| rows::text(row, 0))
        .backend()?
        .collect::<Result<_, _>>()
        .backend()
}

/// The absences for which the tree of `root` was taken over.
fn taken_over_for(connection: &Connection, root: SessionId) -> Result<Vec<AbsenceId>, StoreError> {
    let record = control::root(connection, root)?;
    let changes = record.into_iter().flat_map(|record| record.holder_changes);
    let absences = changes.filter_map(|HolderChange { cause, .. }| match cause {
        HolderChangeCause::Takeover {
            by: TakeoverBy::Absence { absence },
        } => Some(absence),
        _ => None,
    });
    Ok(absences.collect())
}

/// The latest absence of each node that `main` was told of.
///
/// What it was told is what it accepted, whatever the node declares of itself by now.
fn told_of(connection: &Connection, main: SessionId) -> Result<Vec<AbsenceId>, StoreError> {
    let mut told = Vec::new();
    for record in members::read(connection)? {
        let node = record.member.node;
        for number in (1..=record.absences.len() as u64).rev() {
            let absence = AbsenceId { node, number };
            if accept::accepted(connection, main, EventId::of_absence(absence, main))? {
                told.push(absence);
                break;
            }
        }
    }
    Ok(told)
}
