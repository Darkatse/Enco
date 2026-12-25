//! The replica's log and vote, kept in `consensus_log` and `consensus_log_state`.
//!
//! The functions that read and write these tables commit nothing themselves: a storage call
//! that writes more than one statement runs them in one transaction it opens.
use super::{
    Entry, LogId, Storage, TypeConfig, Vote,
    shapes::{Ballot, LogPosition, Payload},
};
use crate::sqlite::{document, optional_document, unsigned};
use crate::store::{BackendResult, encode, signed};
use enco_kernel::StoreError;
use openraft::{
    LogState, OptionalSend, RaftLogReader,
    storage::{IOFlushed, RaftLogStorage},
};
use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior, params};
use std::{
    fmt::Debug,
    io,
    ops::{Bound, RangeBounds},
};

#[derive(Clone)]
pub(super) struct Log {
    storage: Storage,
}

impl Log {
    pub(super) fn new(storage: Storage) -> Self {
        Self { storage }
    }
}

impl RaftLogReader<TypeConfig> for Log {
    async fn try_get_log_entries<RB>(&mut self, range: RB) -> io::Result<Vec<Entry>>
    where
        RB: RangeBounds<u64> + Clone + Debug + OptionalSend,
    {
        let range = (range.start_bound().cloned(), range.end_bound().cloned());
        self.storage
            .run(move |database| entries(&database.connection, range))
            .await
    }

    async fn read_vote(&mut self) -> io::Result<Option<Vote>> {
        self.storage
            .run(|database| vote(&database.connection))
            .await
    }
}

impl RaftLogStorage<TypeConfig> for Log {
    type LogReader = Self;

    async fn get_log_state(&mut self) -> io::Result<LogState<TypeConfig>> {
        self.storage
            .run(|database| {
                let tx = database.connection.transaction().backend()?;
                let last_purged_log_id = purged(&tx)?;
                Ok(LogState {
                    last_log_id: last(&tx)?.or_else(|| last_purged_log_id.clone()),
                    last_purged_log_id,
                })
            })
            .await
    }

    async fn get_log_reader(&mut self) -> Self {
        self.clone()
    }

    async fn save_vote(&mut self, vote: &Vote) -> io::Result<()> {
        let vote = vote.clone();
        self.storage
            .run(move |database| save_vote(&database.connection, &vote))
            .await
    }

    async fn append<I>(&mut self, entries: I, callback: IOFlushed<TypeConfig>) -> io::Result<()>
    where
        I: IntoIterator<Item = Entry> + OptionalSend,
        I::IntoIter: OptionalSend,
    {
        let entries: Vec<_> = entries.into_iter().collect();
        self.storage
            .run(move |database| {
                let tx = database
                    .connection
                    .transaction_with_behavior(TransactionBehavior::Immediate)
                    .backend()?;
                append(&tx, &entries)?;
                tx.commit().backend()
            })
            .await?;
        // The database syncs each commit to disk, so the entries are durable.
        callback.io_completed(Ok(()));
        Ok(())
    }

    async fn truncate_after(&mut self, last: Option<LogId>) -> io::Result<()> {
        self.storage
            .run(move |database| truncate_after(&database.connection, last.as_ref()))
            .await
    }

    async fn purge(&mut self, upto: LogId) -> io::Result<()> {
        self.storage
            .run(move |database| {
                let tx = database
                    .connection
                    .transaction_with_behavior(TransactionBehavior::Immediate)
                    .backend()?;
                purge(&tx, &upto)?;
                tx.commit().backend()
            })
            .await
    }
}

/// The vote this replica last saved; none before its first.
fn vote(connection: &Connection) -> Result<Option<Vote>, StoreError> {
    let ballot: Option<Ballot> = connection
        .query_row("SELECT vote FROM consensus_log_state", [], |row| {
            optional_document(row, 0)
        })
        .backend()?;
    Ok(ballot.map(Vote::from))
}

fn save_vote(connection: &Connection, vote: &Vote) -> Result<(), StoreError> {
    let value = encode(&Ballot::from(vote))?;
    connection
        .execute("UPDATE consensus_log_state SET vote = ?", [value])
        .backend()?;
    Ok(())
}

/// The last entry removed from the front of the log; none while the log starts at its beginning.
fn purged(connection: &Connection) -> Result<Option<LogId>, StoreError> {
    let position: Option<LogPosition> = connection
        .query_row("SELECT purged FROM consensus_log_state", [], |row| {
            optional_document(row, 0)
        })
        .backend()?;
    Ok(position.map(LogId::from))
}

fn log_id(row: &Row<'_>) -> rusqlite::Result<LogId> {
    Ok(LogId::from(LogPosition {
        index: unsigned(row, 0)?,
        term: unsigned(row, 1)?,
        leader: document(row, 2)?,
    }))
}

/// The last entry in the log; none when it holds no entry.
fn last(connection: &Connection) -> Result<Option<LogId>, StoreError> {
    connection
        .query_row(
            "SELECT log_index, term, leader FROM consensus_log ORDER BY log_index DESC LIMIT 1",
            [],
            log_id,
        )
        .optional()
        .backend()
}

/// The entries whose index is in `range`, in order.
fn entries(
    connection: &Connection,
    range: (Bound<u64>, Bound<u64>),
) -> Result<Vec<Entry>, StoreError> {
    // SQLite holds no index beyond `i64::MAX`, so a bound past it selects the same rows.
    let limit = |index: u64| i64::try_from(index).unwrap_or(i64::MAX);
    let first = match range.0 {
        Bound::Included(index) => limit(index),
        Bound::Excluded(index) => limit(index.saturating_add(1)),
        Bound::Unbounded => 0,
    };
    let end = match range.1 {
        Bound::Included(index) => Some(limit(index.saturating_add(1))),
        Bound::Excluded(index) => Some(limit(index)),
        Bound::Unbounded => None,
    };
    connection
        .prepare(
            "SELECT log_index, term, leader, payload FROM consensus_log
             WHERE log_index >= ?1 AND (?2 IS NULL OR log_index < ?2) ORDER BY log_index",
        )
        .backend()?
        .query_map(params![first, end], |row| {
            Ok(Entry {
                log_id: log_id(row)?,
                payload: document::<Payload>(row, 3)?.into(),
            })
        })
        .backend()?
        .collect::<Result<_, _>>()
        .backend()
}

/// Add `entries` to the log.
fn append(connection: &Connection, entries: &[Entry]) -> Result<(), StoreError> {
    let mut insert = connection
        .prepare("INSERT INTO consensus_log(log_index, term, leader, payload) VALUES (?, ?, ?, ?)")
        .backend()?;
    for entry in entries {
        let position = LogPosition::from(&entry.log_id);
        insert
            .execute(params![
                signed(position.index)?,
                signed(position.term)?,
                encode(&position.leader)?,
                encode(&Payload::from(&entry.payload))?
            ])
            .backend()?;
    }
    Ok(())
}

/// Remove every entry after `last`, or every entry when there is none to keep.
fn truncate_after(connection: &Connection, last: Option<&LogId>) -> Result<(), StoreError> {
    let kept = last.map(|last| signed(last.index())).transpose()?;
    connection
        .execute(
            "DELETE FROM consensus_log WHERE ?1 IS NULL OR log_index > ?1",
            [kept],
        )
        .backend()?;
    Ok(())
}

/// Remove every entry up to `upto` from the front of the log, and remember where it now starts.
fn purge(connection: &Connection, upto: &LogId) -> Result<(), StoreError> {
    connection
        .execute(
            "DELETE FROM consensus_log WHERE log_index <= ?",
            [signed(upto.index())?],
        )
        .backend()?;
    let value = encode(&LogPosition::from(upto))?;
    connection
        .execute("UPDATE consensus_log_state SET purged = ?", [value])
        .backend()?;
    Ok(())
}
