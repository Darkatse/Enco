//! A Session actor's commit: appending its facts, consuming the inputs they answer and handing
//! inputs on, in one transaction.
use super::{
    BackendResult, changes::SessionTransaction, database::Database, encode, plans::EncodedWrite,
    rows, sessions, subtree, tree_commits,
};
use enco_core::*;
use enco_kernel::{Commit, CommitOutcome, CommitRejection, StoreError};
mod deliveries;
use rusqlite::{OptionalExtension, params};

/// Commit what the actor of `session` hands over, whose Session this node must hold.
///
/// While a halt waits, also in the commit that consumes it, the Session starts nothing: a child, a
/// message or a delegation rejects the commit, and its boundaries are dropped while its facts still
/// commit. An archive leaves its halts in the transaction that records it, and an archived Session's
/// actor commits nothing once it has taken that halt; so a sender with no halt waiting is
/// unarchived, and its actor alone names its children.
pub(super) fn commit(
    database: &mut Database,
    session: SessionId,
    commit: Commit,
    plan: Option<EncodedWrite>,
) -> Result<CommitOutcome, StoreError> {
    let documents = commit
        .deliveries
        .iter()
        .map(|delivery| encode(&delivery.event))
        .collect::<Result<Vec<_>, _>>()?;
    let mut tx = database.session_transaction()?;
    let row = sessions::recorded(&tx, session)?;
    check_append(&tx, &row, &commit.entries)?;
    check_consumed(&tx, session, &commit)?;
    let halted = subtree::halt_waits(&tx, session)?;
    if halted && deliveries::starts(&commit) {
        return Ok(CommitOutcome::Rejected(CommitRejection::Halted));
    }
    if let Some(plan) = plan {
        plan.insert(&tx)?;
    }
    let root = sessions::root_of(&tx, session)?;
    let pos = tree_commits::next_pos(&tx, root, row.binding.epoch)?;
    tree_commits::append(&mut tx, root, pos, row, &commit.entries)?;
    if !halted && let Err(reason) = deliveries::deliver(&mut tx, &commit, documents)? {
        return Ok(CommitOutcome::Rejected(reason));
    }
    tx.commit()?;
    Ok(CommitOutcome::Committed)
}

/// Check that this node holds the Session of `row`, and that `entries` go on where its Log stops.
fn check_append(
    tx: &SessionTransaction<'_>,
    row: &SessionRecord,
    entries: &[Entry],
) -> Result<(), StoreError> {
    let first = entries.first().ok_or(StoreError::EmptyCommit)?;
    let (session, binding) = (row.id, row.binding);
    if binding.node != tx.node() || binding.epoch != first.pos.epoch {
        return Err(StoreError::Fenced {
            session,
            binding,
            epoch: first.pos.epoch,
        });
    }
    let next_seq: u64 = tx
        .query_row(
            "SELECT COALESCE(MAX(seq),0)+1 FROM log WHERE session_id=? AND epoch=?",
            params![session.to_string(), super::signed(binding.epoch.0)?],
            |row| rows::unsigned(row, 0),
        )
        .backend()?;
    for (i, entry) in entries.iter().enumerate() {
        let expected = LogPos {
            epoch: binding.epoch,
            seq: Seq(next_seq + i as u64),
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
