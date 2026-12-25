//! Appending a Session's Log facts and consuming the input they answer, in one transaction.
use super::{BackendResult, database::Database, encode, plans::EncodedWrite, rows, sessions};
use crate::sqlite::timestamp;
use enco_core::*;
use enco_kernel::{Commit, CommitOutcome, StoreError};
mod deliveries;
use rusqlite::{OptionalExtension, Transaction, params};

pub(super) fn commit(
    database: &mut Database,
    node: NodeId,
    session: SessionId,
    commit: Commit,
    plan: Option<EncodedWrite>,
) -> Result<CommitOutcome, StoreError> {
    let bodies = commit
        .entries
        .iter()
        .map(|entry| encode(&entry.body))
        .collect::<Result<Vec<_>, _>>()?;
    let documents = commit
        .deliveries
        .iter()
        .map(|delivery| encode(&delivery.event))
        .collect::<Result<Vec<_>, _>>()?;
    let mut tx = database.session_transaction()?;
    let row = sessions::recorded(&tx, session)?;
    check_append(&tx, node, &row, &commit.entries)?;
    consume_events(&tx, session, &commit)?;
    if let Err(reason) = deliveries::send(&mut tx, session, &commit, documents)? {
        return Ok(CommitOutcome::Rejected(reason));
    }
    if let Some(plan) = plan {
        plan.insert(&tx)?;
    }

    for (entry, body) in commit.entries.iter().zip(bodies) {
        tx.execute(
            "INSERT INTO log(session_id,epoch,seq,at,body) VALUES (?,?,?,?,?)",
            params![
                session.to_string(),
                super::signed(entry.pos.epoch.0)?,
                super::signed(entry.pos.seq.0)?,
                timestamp(entry.at),
                body
            ],
        )
        .backend()?;
    }
    tx.log_changed(session);
    // The rows are folds of the Log, so they change in the transaction that appends to the Log.
    sessions::apply(&tx, row, &commit.entries)?;
    super::schedules::apply(&tx, session, &commit.entries)?;
    tx.commit()?;
    Ok(CommitOutcome::Committed)
}

/// Check that `node` holds the Session of `row`, and that `entries` go on where its Log stops.
fn check_append(
    tx: &Transaction<'_>,
    node: NodeId,
    row: &SessionRecord,
    entries: &[Entry],
) -> Result<(), StoreError> {
    let first = entries.first().ok_or(StoreError::EmptyCommit)?;
    let (session, binding) = (row.id, row.binding);
    if binding.node != node || binding.epoch != first.pos.epoch {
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

fn consume_events(
    tx: &Transaction<'_>,
    session: SessionId,
    commit: &Commit,
) -> Result<(), StoreError> {
    let accepted = commit.entries.iter().filter_map(|e| match &e.body {
        EntryBody::EventConsumed { event } => Some(event),
        _ => None,
    });
    for event in accepted {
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
        tx.execute("DELETE FROM inbox WHERE event_id=?", [event.id.to_string()])
            .backend()?;
    }
    Ok(())
}
