//! When the nodes of the Space were out of contact with the rest: every absence of each, which
//! stays once it has ended.
use crate::sqlite::{optional_text, text, timestamp};
use crate::store::{BackendResult, signed};
use enco_core::{Absence, AbsenceId, DateTime, NodeId, Utc};
use enco_kernel::StoreError;
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::BTreeMap;

/// Every absence, by the node that was away, in the order they came.
pub(super) fn read(connection: &Connection) -> Result<BTreeMap<NodeId, Vec<Absence>>, StoreError> {
    let mut absences = BTreeMap::<_, Vec<_>>::new();
    let mut rows = connection
        .prepare("SELECT node, since, back_at FROM absences ORDER BY node, number")
        .backend()?;
    let rows = rows
        .query_map([], |row| {
            let absence = Absence {
                since: text(row, 1)?,
                back_at: optional_text(row, 2)?,
            };
            Ok((text(row, 0)?, absence))
        })
        .backend()?;
    for row in rows {
        let (node, absence) = row.backend()?;
        absences.entry(node).or_default().push(absence);
    }
    Ok(absences)
}

/// The absence that `node` is in; none while it is there.
pub(in crate::store) fn of(
    connection: &Connection,
    node: NodeId,
) -> Result<Option<AbsenceId>, StoreError> {
    let number = connection
        .query_row(
            "SELECT number FROM absences WHERE node = ? AND back_at IS NULL",
            [node.to_string()],
            |row| crate::store::rows::unsigned(row, 0),
        )
        .optional()
        .backend()?;
    Ok(number.map(|number| AbsenceId { node, number }))
}

/// Since when the node of `absence`, which is recorded, was away in it.
pub(in crate::store) fn since(
    connection: &Connection,
    absence: AbsenceId,
) -> Result<DateTime<Utc>, StoreError> {
    connection
        .query_row(
            "SELECT since FROM absences WHERE node = ? AND number = ?",
            params![absence.node.to_string(), signed(absence.number)?],
            |row| text(row, 0),
        )
        .backend()
}

/// Write the next absence of `node`; fails while it is in one.
pub(super) fn begin(
    connection: &Connection,
    node: NodeId,
    since: DateTime<Utc>,
) -> Result<(), StoreError> {
    connection
        .execute(
            "INSERT INTO absences(node, number, since)
             SELECT ?1, COALESCE(MAX(number), 0) + 1, ?2 FROM absences WHERE node = ?1",
            params![node.to_string(), timestamp(since)],
        )
        .backend()?;
    Ok(())
}

/// Write that the absence `node` is in ended; fails while it is there.
pub(super) fn end(
    connection: &Connection,
    node: NodeId,
    at: DateTime<Utc>,
) -> Result<(), StoreError> {
    let updated = connection
        .execute(
            "UPDATE absences SET back_at = ? WHERE node = ? AND back_at IS NULL",
            params![timestamp(at), node.to_string()],
        )
        .backend()?;
    super::members::one_updated(updated, "absence", node)
}

/// Write every one of `absences`, those of `node` in order, as they are.
pub(super) fn write(
    connection: &Connection,
    node: NodeId,
    absences: &[Absence],
) -> Result<(), StoreError> {
    for (number, Absence { since, back_at }) in (1..).zip(absences) {
        connection
            .execute(
                "INSERT INTO absences(node, number, since, back_at) VALUES (?, ?, ?, ?)",
                params![
                    node.to_string(),
                    signed(number)?,
                    timestamp(*since),
                    back_at.map(timestamp)
                ],
            )
            .backend()?;
    }
    Ok(())
}

/// Delete every absence.
pub(super) fn clear(connection: &Connection) -> Result<(), StoreError> {
    connection.execute("DELETE FROM absences", []).backend()?;
    Ok(())
}
