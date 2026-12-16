//! Opening the store's database: the hold that makes its store the only one, the schema of a
//! new database, and the node's identity and safe mode kept in it.
use super::{backend, rows};
use crate::sqlite::{self, OpenError};
use enco_core::NodeId;
use enco_kernel::StoreError;
use rusqlite::{Connection, ErrorCode};
use std::{path::Path, time::Duration};

/// The store's format version, written as `PRAGMA user_version` and required when opening.
///
/// It covers the SQLite schema and the JSON kept in it, such as plan records and connection
/// state. A database of any other version is refused and left as it is.
const SCHEMA_VERSION: u32 = 27;

/// The store's connection, with the hold that keeps every other store off its database.
///
/// A database has one voter. The hold lasts as long as the connection, which the voter's tasks
/// keep until they have stopped, so the next store finds no voter still writing.
pub(super) struct Database {
    pub(super) connection: Connection,
    _hold: Connection,
}

/// Take the hold on the database at `path`: an exclusive transaction, never ended, on an empty
/// SQLite database beside it.
///
/// SQLite's file lock keeps out every other holder, in this process and in others. It ends when
/// the connection closes or the process dies, and a child process does not inherit it.
fn hold(path: &Path) -> Result<Connection, StoreError> {
    let mut beside = path.as_os_str().to_owned();
    beside.push(".lock");
    let hold = Connection::open(beside).map_err(backend)?;
    // Another holder is an answer, not something to wait out.
    hold.busy_timeout(Duration::ZERO).map_err(backend)?;
    match hold.execute_batch("BEGIN EXCLUSIVE") {
        Ok(()) => Ok(hold),
        Err(rusqlite::Error::SqliteFailure(failure, _))
            if failure.code == ErrorCode::DatabaseBusy =>
        {
            Err(StoreError::InUse)
        }
        Err(error) => Err(backend(error)),
    }
}

/// Open the database at `path` under its hold, creating its schema and node identity when new.
pub(super) fn open(path: &Path) -> Result<(Database, NodeId), StoreError> {
    let hold = hold(path)?;
    let connection = sqlite::open(path, SCHEMA_VERSION, |tx| {
        tx.execute_batch(include_str!("schema.sql"))?;
        tx.execute(
            "INSERT INTO meta(key,value) VALUES ('node_id',?),('safe_mode','0')",
            [NodeId::new().to_string()],
        )?;
        Ok(())
    })
    .map_err(|error| match error {
        OpenError::Version(found) => StoreError::SchemaVersion {
            found,
            expected: SCHEMA_VERSION,
        },
        OpenError::Sqlite(error) => backend(error),
    })?;
    let node = connection
        .query_row("SELECT value FROM meta WHERE key='node_id'", [], |r| {
            rows::text(r, 0)
        })
        .map_err(backend)?;
    let database = Database {
        connection,
        _hold: hold,
    };
    Ok((database, node))
}

/// Whether the owner turned safe mode on for this node.
pub(super) fn safe_mode(connection: &Connection) -> Result<bool, StoreError> {
    let value: String = connection
        .query_row("SELECT value FROM meta WHERE key='safe_mode'", [], |r| {
            r.get(0)
        })
        .map_err(backend)?;
    match value.as_str() {
        "0" => Ok(false),
        "1" => Ok(true),
        _ => Err(backend("invalid safe_mode value")),
    }
}

pub(super) fn set_safe_mode(connection: &Connection, enabled: bool) -> Result<(), StoreError> {
    connection
        .execute(
            "UPDATE meta SET value=? WHERE key='safe_mode'",
            [if enabled { "1" } else { "0" }],
        )
        .map_err(backend)?;
    Ok(())
}
