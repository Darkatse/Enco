//! The owner's memories: each one's latest record, until it is forgotten.
//!
//! A record is written when a memory is saved or corrected, or a snapshot that holds it is
//! installed. Forgetting the memory deletes it.
use crate::sqlite::{text, timestamp, unsigned};
use crate::store::{BackendResult, signed};
use enco_core::{Memory, MemoryId};
use enco_kernel::StoreError;
use rusqlite::{Connection, Row, params};

/// The columns of a memory's row, in the order [`memory`] reads them.
const COLUMNS: &str = "id, text, pinned, created_at, updated_at, rev";

fn memory(row: &Row<'_>) -> rusqlite::Result<Memory> {
    Ok(Memory {
        id: text(row, 0)?,
        text: text(row, 1)?,
        pinned: row.get(2)?,
        created_at: text(row, 3)?,
        updated_at: text(row, 4)?,
        rev: unsigned(row, 5)?,
    })
}

/// The memories that `rest`, the end of a query over their rows, selects and orders.
fn select(connection: &Connection, rest: &str) -> Result<Vec<Memory>, StoreError> {
    connection
        .prepare(&format!("SELECT {COLUMNS} FROM memories {rest}"))
        .backend()?
        .query_map([], memory)
        .backend()?
        .collect::<Result<_, _>>()
        .backend()
}

/// Every memory, in identity order.
pub(in crate::store) fn read(connection: &Connection) -> Result<Vec<Memory>, StoreError> {
    select(connection, "ORDER BY id")
}

/// The pinned memories, in identity order.
pub(in crate::store) fn pinned(connection: &Connection) -> Result<Vec<Memory>, StoreError> {
    select(connection, "WHERE pinned = 1 ORDER BY id")
}

/// Replace the record of `memory`'s identity with it.
pub(in crate::store) fn write(connection: &Connection, memory: &Memory) -> Result<(), StoreError> {
    connection
        .execute(
            &format!("INSERT OR REPLACE INTO memories({COLUMNS}) VALUES (?, ?, ?, ?, ?, ?)"),
            params![
                memory.id.to_string(),
                memory.text.as_str(),
                memory.pinned,
                timestamp(memory.created_at),
                timestamp(memory.updated_at),
                signed(memory.rev)?,
            ],
        )
        .backend()?;
    Ok(())
}

/// Delete the record of the memory `id`, which has one.
pub(in crate::store) fn forget(connection: &Connection, id: MemoryId) -> Result<(), StoreError> {
    let deleted = connection
        .execute("DELETE FROM memories WHERE id = ?", [id.to_string()])
        .backend()?;
    if deleted == 0 {
        return Err(StoreError::backend(format!("memory {id} has no record")));
    }
    Ok(())
}

/// Remove every record, before a snapshot's take their place.
pub(in crate::store) fn clear(connection: &Connection) -> Result<(), StoreError> {
    connection.execute_batch("DELETE FROM memories;").backend()
}
