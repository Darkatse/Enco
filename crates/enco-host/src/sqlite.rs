//! Shared SQLite representation rules; each authority retains its own schema and owner.
use enco_core::{DateTime, Utc};
use rusqlite::{Connection, Row, Transaction, TransactionBehavior, types::Type};
use serde::de::DeserializeOwned;
use std::{path::Path, sync::Arc};
use tokio::task::JoinError;

/// A database whose operations run one at a time, in the order they were requested.
///
/// An operation is requested when its future is first polled. It waits its turn in a fair queue
/// and then runs on the blocking pool, so which one runs next is decided by when each was
/// requested, not by which thread wakes first.
pub(crate) struct Ordered<D = Connection>(Arc<tokio::sync::Mutex<D>>);

impl<D> Clone for Ordered<D> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<D: Send + 'static> Ordered<D> {
    pub(crate) fn new(database: D) -> Self {
        Self(Arc::new(tokio::sync::Mutex::new(database)))
    }

    /// Run `operation` once every operation requested before it has finished.
    ///
    /// An operation that has started runs to its end even when its caller stops waiting. Fails
    /// when the operation panics, or when the runtime shuts down before it starts.
    pub(crate) async fn run<T: Send + 'static>(
        &self,
        operation: impl FnOnce(&mut D) -> T + Send + 'static,
    ) -> Result<T, JoinError> {
        let mut database = self.0.clone().lock_owned().await;
        tokio::task::spawn_blocking(move || operation(&mut database)).await
    }
}

/// Why a database did not open.
#[derive(Debug, thiserror::Error)]
pub(crate) enum OpenError {
    /// The database has this schema version, not the one asked for; nothing was written to it.
    #[error("schema version {0}")]
    Version(u32),
    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
}

/// Open the database at `path`, whose schema has version `version`.
///
/// A database with no schema gets the one `create` writes, with its version, in one
/// transaction. A database of another version is refused before anything is written to it.
pub(crate) fn open(
    path: &Path,
    version: u32,
    create: impl FnOnce(&Transaction<'_>) -> rusqlite::Result<()>,
) -> Result<Connection, OpenError> {
    let mut connection = Connection::open(path)?;
    let new = match schema_version(&connection)? {
        None => {
            // WAL initializes the file header, after which changing this mode requires VACUUM.
            connection.pragma_update(None, "auto_vacuum", "INCREMENTAL")?;
            true
        }
        Some(found) if found == version => false,
        Some(found) => return Err(OpenError::Version(found)),
    };
    connection.execute_batch(
        "PRAGMA journal_mode=WAL;
         PRAGMA synchronous=FULL;
         PRAGMA foreign_keys=ON;
         PRAGMA busy_timeout=5000;",
    )?;
    if new {
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        create(&tx)?;
        tx.pragma_update(None, "user_version", version)?;
        tx.commit()?;
    }
    Ok(connection)
}

/// `PRAGMA user_version` of an existing schema, or `None` for a database with no schema yet.
fn schema_version(connection: &Connection) -> rusqlite::Result<Option<u32>> {
    let empty: bool = connection.query_row(
        "SELECT NOT EXISTS(SELECT 1 FROM sqlite_master)",
        [],
        |row| row.get(0),
    )?;
    if empty {
        return Ok(None);
    }
    connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map(Some)
}

/// A time as a column holds it, which `text` reads back unchanged.
///
/// It is written in full, so a row equals the fact it was written from at any precision; and
/// always with nine fractional digits, so the order of the text is the order of the times.
pub(crate) fn timestamp(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(chrono::SecondsFormat::Nanos, true)
}

pub(crate) fn text<T: DeserializeOwned>(row: &Row<'_>, col: usize) -> rusqlite::Result<T> {
    serde_json::from_value(serde_json::Value::String(row.get(col)?))
        .map_err(|e| rusqlite::Error::FromSqlConversionFailure(col, Type::Text, Box::new(e)))
}

/// The failure of a row whose text column `col` holds `value`, which is no `what` this host knows.
pub(crate) fn unknown(col: usize, what: &str, value: &str) -> rusqlite::Error {
    let error = format!("unknown {what} {value}").into();
    rusqlite::Error::FromSqlConversionFailure(col, Type::Text, error)
}

pub(crate) fn document<T: DeserializeOwned>(row: &Row<'_>, col: usize) -> rusqlite::Result<T> {
    let raw: String = row.get(col)?;
    serde_json::from_str(&raw)
        .map_err(|e| rusqlite::Error::FromSqlConversionFailure(col, Type::Text, Box::new(e)))
}

pub(crate) fn optional_document<T: DeserializeOwned>(
    row: &Row<'_>,
    col: usize,
) -> rusqlite::Result<Option<T>> {
    match row.get_ref(col)? {
        rusqlite::types::ValueRef::Null => Ok(None),
        _ => document(row, col).map(Some),
    }
}

pub(crate) fn unsigned(row: &Row<'_>, col: usize) -> rusqlite::Result<u64> {
    let value: i64 = row.get(col)?;
    u64::try_from(value).map_err(|_| rusqlite::Error::IntegralValueOutOfRange(col, value))
}

pub(crate) fn optional_unsigned(row: &Row<'_>, col: usize) -> rusqlite::Result<Option<u64>> {
    match row.get_ref(col)? {
        rusqlite::types::ValueRef::Null => Ok(None),
        _ => unsigned(row, col).map(Some),
    }
}

pub(crate) fn optional_text<T: DeserializeOwned>(
    row: &Row<'_>,
    col: usize,
) -> rusqlite::Result<Option<T>> {
    match row.get_ref(col)? {
        rusqlite::types::ValueRef::Null => Ok(None),
        _ => text(row, col).map(Some),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Mutex, mpsc};

    #[tokio::test]
    async fn operations_run_in_the_order_they_were_requested() {
        let ordered = Ordered::new(Connection::open_in_memory().unwrap());
        let (release, held) = mpsc::channel::<()>();
        let done = Arc::new(Mutex::new(Vec::new()));
        // The first operation keeps the connection until every other one has asked for it.
        let first = ordered.run(move |_| held.recv().unwrap());
        let rest = futures_util::future::join_all((1..=8).map(|number| {
            let done = done.clone();
            ordered.run(move |_| done.lock().unwrap().push(number))
        }));
        let (first, rest, ()) =
            tokio::join!(biased; first, rest, async { release.send(()).unwrap() });
        first.unwrap();
        for finished in rest {
            finished.unwrap();
        }
        assert_eq!(*done.lock().unwrap(), (1..=8).collect::<Vec<_>>());
    }

    #[test]
    fn a_time_is_written_in_full_and_its_text_keeps_the_order_of_times() {
        let whole: DateTime<Utc> = "2026-12-06T12:00:00Z".parse().unwrap();
        let next = whole + chrono::Duration::nanoseconds(1);
        // A whole second comes before any later instant within it, as text too.
        assert!(timestamp(whole) < timestamp(next));
        let connection = Connection::open_in_memory().unwrap();
        let read: DateTime<Utc> = connection
            .query_row("SELECT ?", [timestamp(next)], |row| text(row, 0))
            .unwrap();
        assert_eq!(read, next);
    }
}
