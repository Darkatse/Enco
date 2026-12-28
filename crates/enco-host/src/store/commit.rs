//! A Session actor's commit: appending its facts, consuming the inputs they answer and handing
//! inputs on, in one transaction.
use super::{
    BackendResult, changes::SessionTransaction, database::Database, encode, own_lease::OwnLease,
    plans::EncodedWrite, rows, sessions, subtree, tree_commits,
};
use enco_core::*;
use enco_kernel::{Commit, CommitOutcome, CommitRejection, StoreError};
mod deliveries;
use rusqlite::{Connection, OptionalExtension, params};

/// Commit what the actor of `session` hands over, whose Session this node must hold and by its
/// `lease` go on with.
///
/// While a halt waits, also in the commit that consumes it, the Session starts nothing: a child, a
/// message or a delegation rejects the commit, and its boundaries are dropped while its facts still
/// commit. An archive leaves its halts in the transaction that records it, and an archived
/// Session's actor commits nothing once it has taken that halt; so a sender with no halt waiting is
/// unarchived, and its actor alone names its children.
pub(super) fn commit(
    database: &mut Database,
    lease: &OwnLease,
    session: SessionId,
    commit: &Commit,
    plan: Option<EncodedWrite>,
) -> Result<CommitOutcome, StoreError> {
    let documents = commit
        .deliveries
        .iter()
        .map(|delivery| encode(&delivery.event))
        .collect::<Result<Vec<_>, _>>()?;
    let mut tx = database.session_transaction()?;
    let row = sessions::recorded(&tx, session)?;
    let first = commit.entries.first().ok_or(StoreError::EmptyCommit)?;
    let pos = tree_commits::next_as_holder(&tx, &row, first.pos.epoch, lease)?;
    check_append(&tx, session, pos.epoch, &commit.entries)?;
    check_consumed(&tx, session, commit)?;
    let halted = subtree::halt_waits(&tx, session)?;
    if halted && deliveries::starts(commit) {
        return Ok(CommitOutcome::Rejected(CommitRejection::Halted));
    }
    if let Some(plan) = plan {
        plan.insert(&tx)?;
    }
    tree_commits::append(&mut tx, pos, row, &commit.entries)?;
    if !halted && let Err(reason) = deliveries::deliver(&mut tx, commit, documents)? {
        return Ok(CommitOutcome::Rejected(reason));
    }
    tx.commit()?;
    Ok(CommitOutcome::Committed)
}

/// Check that `entries`, written in the hold `epoch`, go on where the Log of `session` stops.
fn check_append(
    connection: &Connection,
    session: SessionId,
    epoch: Epoch,
    entries: &[Entry],
) -> Result<(), StoreError> {
    let last: Option<u64> = connection
        .query_row(
            "SELECT seq FROM log WHERE session_id=? ORDER BY epoch DESC,seq DESC LIMIT 1",
            [session.to_string()],
            |row| rows::unsigned(row, 0),
        )
        .optional()
        .backend()?;
    let next = last.map_or(1, |last| last + 1);
    for (seq, entry) in (next..).zip(entries) {
        let expected = LogPos {
            epoch,
            seq: Seq(seq),
        };
        if entry.pos != expected {
            return Err(StoreError::OutOfOrder {
                session,
                expected,
                got: entry.pos,
            });
        }
    }
    Ok(())
}

/// Check that each input `commit` consumes waits in the Session's Inbox as it is.
fn check_consumed(
    tx: &SessionTransaction<'_>,
    session: SessionId,
    commit: &Commit,
) -> Result<(), StoreError> {
    for event in commit
        .entries
        .iter()
        .filter_map(|entry| entry.body.consumed())
    {
        let stored: Option<Event> = tx
            .query_row(
                "SELECT event
                 FROM inbox
                 WHERE event_id=? AND session_id=?",
                params![event.id.to_string(), session.to_string()],
                |row| rows::document(row, 0),
            )
            .optional()
            .backend()?;
        if stored.as_ref() != Some(event) {
            return Err(StoreError::Inbox(format!(
                "event {} is missing, already consumed or changed",
                event.id
            )));
        }
    }
    Ok(())
}
