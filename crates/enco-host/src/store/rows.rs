//! The store's values as SQLite keeps them: rows read into Session records, Log entries and
//! schedules, and values written as what a column holds.
use super::BackendResult;
pub(super) use crate::sqlite::{document, text, unsigned};
use enco_core::*;
use enco_kernel::StoreError;
use rusqlite::Row;

/// A value as the JSON document a column holds, which [`document`] reads back.
pub(in crate::store) fn encode(value: &impl serde::Serialize) -> Result<String, StoreError> {
    serde_json::to_string(value).backend()
}

/// A number as the signed one a column holds, which [`unsigned`] reads back; fails when it does
/// not fit.
pub(in crate::store) fn signed(value: u64) -> Result<i64, StoreError> {
    i64::try_from(value).backend()
}

pub(super) fn session(row: &Row<'_>) -> rusqlite::Result<SessionRecord> {
    Ok(SessionRecord {
        id: text(row, 0)?,
        name: text(row, 1)?,
        parent: crate::sqlite::optional_text(row, 9)?
            .map(|id| {
                Ok::<_, rusqlite::Error>(SessionRef {
                    id,
                    name: text(row, 10)?,
                })
            })
            .transpose()?,
        archived_at: crate::sqlite::optional_text(row, 4)?,
        log_ended: row.get(5)?,
        created_at: text(row, 2)?,
        binding: binding(row, 3)?,
        profile: text(row, 6)?,
        working_dir: working_dir(row, 7, 8)?,
    })
}

/// The Binding of a tree, from the column that holds the node its root was created to run on.
pub(super) fn binding(row: &Row<'_>, node: usize) -> rusqlite::Result<Binding> {
    text(row, node).map(Binding::first)
}

/// A working directory from the two columns that hold its node and its path.
pub(super) fn working_dir(row: &Row<'_>, node: usize, path: usize) -> rusqlite::Result<WorkingDir> {
    WorkingDir::new(text(row, node)?, row.get::<_, String>(path)?.into()).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(
            path,
            rusqlite::types::Type::Text,
            Box::new(error),
        )
    })
}

pub(super) fn entry(row: &Row<'_>) -> rusqlite::Result<Entry> {
    Ok(Entry {
        pos: LogPos {
            epoch: Epoch(unsigned(row, 0)?),
            seq: Seq(unsigned(row, 1)?),
        },
        at: text(row, 2)?,
        body: document(row, 3)?,
    })
}

pub(super) fn schedule(row: &Row<'_>) -> rusqlite::Result<Schedule> {
    Ok(Schedule {
        id: text(row, 0)?,
        session: text(row, 1)?,
        rule: document(row, 2)?,
        message: row.get(3)?,
        created_at: text(row, 4)?,
        state: text(row, 5)?,
        last: match row.get_ref(6)? {
            rusqlite::types::ValueRef::Null => None,
            _ => Some(Occurrence {
                due_at: text(row, 6)?,
                event: text(row, 7)?,
            }),
        },
    })
}
