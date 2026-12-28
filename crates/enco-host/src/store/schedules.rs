//! Schedule rows, each the fold of its Session's own facts, written only by that Session's
//! commits.
//!
//! Readers see the effective view: the rows with the pending cancels and reminders applied. That
//! includes the Session's own scheduling calls and the Inbox's write precondition for Events
//! naming a schedule.
use super::{
    BackendResult, encode, rows,
    sessions::{self, FROM, UNARCHIVED},
};
use crate::sqlite::timestamp;
use enco_core::*;
use enco_kernel::{Contact, StoreError};
use rusqlite::{Connection, Transaction, params};

const COLUMNS: &str = "id,session_id,rule,message,created_at,state,last_due,last_event_id";

/// The schedules of every unarchived Session, in their effective view.
pub(super) fn all(connection: &Connection) -> Result<Vec<Schedule>, StoreError> {
    of_owners(connection, |_| true)
}

/// The schedules of the unarchived Sessions whose reminders `node` gives, in their effective view.
///
/// They are those it holds, and those of the nodes that are gone by its `contact`.
pub(super) fn given_by(
    connection: &Connection,
    node: NodeId,
    contact: &Contact,
) -> Result<Vec<Schedule>, StoreError> {
    of_owners(connection, |binding| {
        binding.node == node || contact.is_gone(binding.node)
    })
}

/// One Session's schedules in their effective view; none once it is archived.
pub(super) fn of(connection: &Connection, session: SessionId) -> Result<Vec<Schedule>, StoreError> {
    if sessions::is_archived(connection, session)? {
        return Ok(Vec::new());
    }
    Ok(effective(connection, session)?.rows())
}

/// The schedules of the unarchived Sessions whose Binding `chosen` accepts, in their effective
/// view.
fn of_owners(
    connection: &Connection,
    chosen: impl Fn(Binding) -> bool,
) -> Result<Vec<Schedule>, StoreError> {
    let owners = connection
        .prepare(&format!(
            "SELECT s.id,b.node,b.epoch FROM {FROM}
             WHERE {UNARCHIVED} AND EXISTS(SELECT 1 FROM schedules c WHERE c.session_id=s.id)
             ORDER BY s.id"
        ))
        .backend()?
        .query_map([], |row| {
            Ok((rows::text(row, 0)?, rows::binding(row, 1, 2)?))
        })
        .backend()?
        .collect::<Result<Vec<(SessionId, Binding)>, _>>()
        .backend()?;
    let mut all = Vec::new();
    for (owner, _) in owners.into_iter().filter(|(_, binding)| chosen(*binding)) {
        all.extend(effective(connection, owner)?.rows());
    }
    Ok(all)
}

/// One Session's materialized rows: the fold of its Log.
fn committed(connection: &Connection, session: SessionId) -> Result<Vec<Schedule>, StoreError> {
    connection
        .prepare(&format!(
            "SELECT {COLUMNS} FROM schedules WHERE session_id=? ORDER BY id"
        ))
        .backend()?
        .query_map([session.to_string()], rows::schedule)
        .backend()?
        .collect::<Result<Vec<_>, _>>()
        .backend()
}

/// The same fold that commits a consumed cancel or reminder, continued over the pending Inbox.
pub(super) fn effective(
    connection: &Connection,
    session: SessionId,
) -> Result<ScheduleFold, StoreError> {
    let mut fold = ScheduleFold::from_rows(session, committed(connection, session)?);
    for event in sessions::pending(connection, session)? {
        fold.consume(&event);
    }
    Ok(fold)
}

/// Fold the facts a Session's commit appends into its rows.
///
/// A fact about a schedule the Session never created fails the commit: no producer may record
/// one.
pub(super) fn apply(
    tx: &Transaction<'_>,
    session: SessionId,
    entries: &[Entry],
) -> Result<(), StoreError> {
    let before = committed(tx, session)?;
    let mut fold = ScheduleFold::from_rows(session, before.iter().cloned());
    for entry in entries {
        fold.apply(&entry.body);
    }
    if let Some(schedule) = fold.unknown().next() {
        return Err(StoreError::UnknownSchedule { session, schedule });
    }
    for row in fold.rows() {
        if before.contains(&row) {
            continue;
        }
        tx.execute(
            &format!(
                "INSERT INTO schedules({COLUMNS}) VALUES (?,?,?,?,?,?,?,?)
                 ON CONFLICT(id) DO UPDATE SET rule=excluded.rule,message=excluded.message,
                   created_at=excluded.created_at,state=excluded.state,
                   last_due=excluded.last_due,last_event_id=excluded.last_event_id"
            ),
            params![
                row.id.to_string(),
                row.session.to_string(),
                encode(&row.rule)?,
                row.message,
                timestamp(row.created_at),
                state_name(row.state),
                row.last.map(|last| timestamp(last.due_at)),
                row.last.map(|last| last.event.to_string()),
            ],
        )
        .backend()?;
    }
    Ok(())
}

/// Fold a Session's rows anew from `log`, the whole of its Log as it is now.
pub(super) fn refold(
    tx: &Transaction<'_>,
    session: SessionId,
    log: &[Entry],
) -> Result<(), StoreError> {
    remove(tx, session)?;
    apply(tx, session, log)
}

/// Remove every schedule of a Session.
pub(super) fn remove(tx: &Transaction<'_>, session: SessionId) -> Result<(), StoreError> {
    tx.execute(
        "DELETE FROM schedules WHERE session_id=?",
        [session.to_string()],
    )
    .backend()?;
    Ok(())
}

fn state_name(state: ScheduleState) -> &'static str {
    match state {
        ScheduleState::Active => "active",
        ScheduleState::Done => "done",
        ScheduleState::Cancelled => "cancelled",
    }
}
