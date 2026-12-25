//! Halting the Sessions of a subtree, and archiving a child with every Session under it.
//!
//! A subtree is halted by one halt to the Session at its top, which the node that holds the tree
//! passes down as it accepts it. An archive gives each Session its own halt, the last input the
//! Session accepts.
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

/// Give each unarchived Session under the one `halt` was given to its own halt from it.
pub(super) fn pass_down(tx: &mut SessionTransaction<'_>, halt: &Event) -> Result<(), StoreError> {
    let subtree = sessions::node_sessions(tx)?.unarchived_subtree(halt.session);
    let below = subtree.into_iter().filter(|below| *below != halt.session);
    let halts: Vec<_> = below.map(|below| halt.passed_down(below)).collect();
    write_halts(tx, &halts)
}

/// The Sessions of the subtree under `top` that were given the halt `top` was given as `halt`, `top`
/// first.
///
/// An input that was accepted is never forgotten, so this reads the same at any later time.
pub(super) fn halted(
    connection: &Connection,
    top: SessionId,
    halt: EventId,
) -> Result<Vec<SessionRef>, StoreError> {
    let mut halted = Vec::new();
    for session in sessions::node_sessions(connection)?.subtree(top) {
        if accept::accepted(connection, EventId::halt_at(halt, top, session))? {
            halted.push(sessions::recorded(connection, session)?.reference());
        }
    }
    Ok(halted)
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

/// Archive a child with its unarchived subtree in one commit, and give each its halt, or answer that
/// the child was archived already.
///
/// The one archive recorded for the child archives its whole subtree: the rows follow it at once,
/// so their names are free as soon as it commits.
pub(super) fn archive_child(
    database: &mut Database,
    child: SessionId,
    by: Option<SessionRef>,
    at: DateTime<Utc>,
) -> Result<Result<(), SessionArchived>, StoreError> {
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
    tx.commit()?;
    Ok(Ok(()))
}
