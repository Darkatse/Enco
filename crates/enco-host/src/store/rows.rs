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
        root: text(row, 2)?,
        created_at: text(row, 3)?,
        created_in: Epoch(unsigned(row, 4)?),
        binding: binding(row, 5, 6)?,
        archived_at: crate::sqlite::optional_text(row, 7)?,
        log_ended: row.get(8)?,
        profile: text(row, 9)?,
        working_dir: working_dir(row, 10, 11)?,
        parent: crate::sqlite::optional_text(row, 12)?
            .map(|id| {
                Ok::<_, rusqlite::Error>(SessionRef {
                    id,
                    name: text(row, 13)?,
                })
            })
            .transpose()?,
    })
}

/// A Binding from the two columns that hold its node and its epoch.
pub(super) fn binding(row: &Row<'_>, node: usize, epoch: usize) -> rusqlite::Result<Binding> {
    Ok(Binding {
        node: text(row, node)?,
        epoch: Epoch(unsigned(row, epoch)?),
    })
}

/// Where a commit stands, from the first two columns, which hold its hold and its number.
pub(super) fn commit_pos(row: &Row<'_>) -> rusqlite::Result<CommitPos> {
    Ok(CommitPos {
        epoch: Epoch(unsigned(row, 0)?),
        number: unsigned(row, 1)?,
    })
}

/// Where a commit stands, as what those two columns hold, to compare them with; none stands before
/// every commit.
pub(super) fn commit_columns(pos: Option<CommitPos>) -> Result<(i64, i64), StoreError> {
    pos.map_or(Ok((0, 0)), |pos| {
        Ok((signed(pos.epoch.0)?, signed(pos.number)?))
    })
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
