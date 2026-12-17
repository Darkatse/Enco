//! The two tables this voter's Raft log and state are kept in.
//!
//! No function here commits: the caller opens a transaction where several must commit together.
use super::{
    Entry, LogId, StoredMembership, Vote,
    shapes::{Ballot, Group, LogPosition, Payload},
};
use crate::sqlite::{document, optional_document, unsigned};
use crate::store::{backend, encode, signed};
use enco_kernel::StoreError;
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::ops::Bound;

/// A membership in force, and the position of the entry that set it.
#[derive(Serialize, Deserialize)]
struct GroupInForce {
    since: Option<LogPosition>,
    group: Group,
}

fn state<T: DeserializeOwned>(
    connection: &Connection,
    column: &str,
) -> Result<Option<T>, StoreError> {
    connection
        .query_row(
            &format!("SELECT {column} FROM consensus_state"),
            [],
            |row| optional_document(row, 0),
        )
        .map_err(backend)
}

fn set_state<T: Serialize>(
    connection: &Connection,
    column: &str,
    value: Option<&T>,
) -> Result<(), StoreError> {
    let value = value.map(encode).transpose()?;
    connection
        .execute(&format!("UPDATE consensus_state SET {column} = ?"), [value])
        .map_err(backend)?;
    Ok(())
}

/// The vote this voter last saved; none before its first.
pub(super) fn vote(connection: &Connection) -> Result<Option<Vote>, StoreError> {
    Ok(state::<Ballot>(connection, "vote")?.map(Vote::from))
}

pub(super) fn save_vote(connection: &Connection, vote: &Vote) -> Result<(), StoreError> {
    set_state(connection, "vote", Some(&Ballot::from(vote)))
}

/// The last entry removed from the front of the log; none while the log starts at its beginning.
pub(super) fn purged(connection: &Connection) -> Result<Option<LogId>, StoreError> {
    Ok(state::<LogPosition>(connection, "purged")?.map(LogId::from))
}

/// The last entry the state machine applied; none before the first.
pub(super) fn applied(connection: &Connection) -> Result<Option<LogId>, StoreError> {
    Ok(state::<LogPosition>(connection, "applied")?.map(LogId::from))
}

pub(super) fn set_applied(
    connection: &Connection,
    applied: Option<&LogId>,
) -> Result<(), StoreError> {
    set_state(
        connection,
        "applied",
        applied.map(LogPosition::from).as_ref(),
    )
}

/// The membership the state machine has applied; the empty one before the first.
pub(super) fn membership(connection: &Connection) -> Result<StoredMembership, StoreError> {
    let in_force = state::<GroupInForce>(connection, "membership")?;
    Ok(in_force.map_or_else(StoredMembership::default, |in_force| {
        StoredMembership::new(in_force.since.map(LogId::from), in_force.group.into())
    }))
}

pub(super) fn set_membership(
    connection: &Connection,
    membership: &StoredMembership,
) -> Result<(), StoreError> {
    // No membership yet is the absent value, never a stored empty one.
    let in_force = (*membership != StoredMembership::default()).then(|| GroupInForce {
        since: membership.log_id().as_ref().map(LogPosition::from),
        group: membership.membership().into(),
    });
    set_state(connection, "membership", in_force.as_ref())
}

fn log_id(row: &Row<'_>) -> rusqlite::Result<LogId> {
    Ok(LogId::from(LogPosition {
        index: unsigned(row, 0)?,
        term: unsigned(row, 1)?,
        leader: document(row, 2)?,
    }))
}

/// The last entry in the log; none when it holds no entry.
pub(super) fn last(connection: &Connection) -> Result<Option<LogId>, StoreError> {
    connection
        .query_row(
            "SELECT log_index, term, leader FROM consensus_log ORDER BY log_index DESC LIMIT 1",
            [],
            log_id,
        )
        .optional()
        .map_err(backend)
}

/// The entries whose index is in `range`, in order.
pub(super) fn entries(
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
        .map_err(backend)?
        .query_map(params![first, end], |row| {
            Ok(Entry {
                log_id: log_id(row)?,
                payload: document::<Payload>(row, 3)?.into(),
            })
        })
        .map_err(backend)?
        .collect::<Result<_, _>>()
        .map_err(backend)
}

/// Add `entries` to the log.
pub(super) fn append(connection: &Connection, entries: &[Entry]) -> Result<(), StoreError> {
    let mut insert = connection
        .prepare("INSERT INTO consensus_log(log_index, term, leader, payload) VALUES (?, ?, ?, ?)")
        .map_err(backend)?;
    for entry in entries {
        let position = LogPosition::from(&entry.log_id);
        insert
            .execute(params![
                signed(position.index)?,
                signed(position.term)?,
                encode(&position.leader)?,
                encode(&Payload::from(&entry.payload))?
            ])
            .map_err(backend)?;
    }
    Ok(())
}

/// Remove every entry after `last`, or every entry when there is none to keep.
pub(super) fn truncate_after(
    connection: &Connection,
    last: Option<&LogId>,
) -> Result<(), StoreError> {
    let kept = last.map(|last| signed(last.index())).transpose()?;
    connection
        .execute(
            "DELETE FROM consensus_log WHERE ?1 IS NULL OR log_index > ?1",
            [kept],
        )
        .map_err(backend)?;
    Ok(())
}

/// Remove every entry up to `upto` from the front of the log, and remember where it now starts.
pub(super) fn purge(connection: &Connection, upto: &LogId) -> Result<(), StoreError> {
    connection
        .execute(
            "DELETE FROM consensus_log WHERE log_index <= ?",
            [signed(upto.index())?],
        )
        .map_err(backend)?;
    set_state(connection, "purged", Some(&LogPosition::from(upto)))
}
