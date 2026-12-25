//! Halting a Session, and archiving a child, each with every Session under it.
//!
//! Each Session halted or archived gets one halt from the node that holds the tree; the halt of an
//! archive is the last input the Session accepts.
use super::{
    BackendResult, accept, changes::SessionTransaction, database::Database, sessions, tree_commits,
};
use enco_core::*;
use enco_kernel::{Accepted, SessionArchived, StoreError};
use rusqlite::Connection;

/// Write `halts` through the Inbox's write function.
///
/// Each is new, and for a Session that is not archived or that has yet to get the halt of its
/// archive, so the Inbox takes every one.
pub(super) fn write_halts(
    tx: &mut SessionTransaction<'_>,
    halts: &[Event],
) -> Result<(), StoreError> {
    let accepted = accept::events_in(tx, &accept::encode_events(halts)?)?;
    for (halt, accepted) in halts.iter().zip(accepted) {
        if accepted != Accepted::New {
            return Err(StoreError::backend(format!(
                "session {} did not take the halt of its subtree: {accepted:?}",
                halt.session
            )));
        }
    }
    Ok(())
}

/// Whether a halt waits in the Session's Inbox.
pub(super) fn halt_waits(connection: &Connection, session: SessionId) -> Result<bool, StoreError> {
    connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM inbox
                           WHERE session_id=? AND json_extract(event, '$.body.kind') = 'halt')",
            [session.to_string()],
            |row| row.get(0),
        )
        .backend()
}

/// Halt the unarchived subtree under `top` in one commit; returns it top first, or that `top` is
/// archived.
///
/// `top` receives the halt from `source`, and its descendants from their parent.
pub(super) fn halt(
    database: &mut Database,
    top: SessionId,
    source: &EventSource,
    by: Option<SessionRef>,
    at: DateTime<Utc>,
) -> Result<Result<Vec<SessionRef>, SessionArchived>, StoreError> {
    let mut tx = database.session_transaction()?;
    let row = sessions::recorded(&tx, top)?;
    if row.archived_at.is_some() {
        return Ok(Err(SessionArchived::here(row.reference())));
    }
    let halt = Halt {
        root: row.reference(),
        by,
    };
    let sessions = sessions::node_sessions(&tx)?.unarchived_subtree(top);
    let halts: Vec<_> = sessions
        .iter()
        .map(|session| Event {
            id: EventId::new(),
            session: *session,
            source: if *session == top {
                source.clone()
            } else {
                EventSource::Parent
            },
            body: EventBody::Halt(halt.clone()),
            received_at: at,
        })
        .collect();
    write_halts(&mut tx, &halts)?;
    let halted = sessions::references(&tx, &sessions)?;
    tx.commit()?;
    Ok(Ok(halted))
}

/// Archive a child with its unarchived subtree in one commit, and give each its halt; returns them
/// child first, or that the child was archived already.
///
/// The one archive recorded for the child archives its whole subtree: the rows follow it at once,
/// so their names are free as soon as it commits.
pub(super) fn archive_child(
    database: &mut Database,
    child: SessionId,
    by: Option<SessionRef>,
    at: DateTime<Utc>,
) -> Result<Result<Vec<SessionRef>, SessionArchived>, StoreError> {
    let mut tx = database.session_transaction()?;
    let row = sessions::recorded(&tx, child)?;
    if row.archived_at.is_some() {
        return Ok(Err(SessionArchived::here(row.reference())));
    }
    let archive = Archive {
        top: row.reference(),
        by,
        at,
    };
    let root = sessions::root_of(&tx, child)?;
    let pos = tree_commits::next_pos(&tx, root, row.binding.epoch)?;
    let taken = tree_commits::archive_child(&mut tx, root, pos, &archive)?;
    let halts: Vec<_> = taken.iter().map(|session| archive.halt(*session)).collect();
    write_halts(&mut tx, &halts)?;
    let archived = sessions::references(&tx, &taken)?;
    tx.commit()?;
    Ok(Ok(archived))
}
