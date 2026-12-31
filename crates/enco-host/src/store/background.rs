//! What the Log and the Inbox of a Session say of its commands in the background.
//!
//! These are two questions. Which commands the Session waits for: those its calls settled with. And
//! whether a halt stops the command of a call: any halt after the call does, whatever the call
//! settled with. Where the answer to a call was lost, the Log does not say that a command goes on,
//! and yet it may.
use super::{BackendResult, FullNodeStore, StoreError, rows, subtree};
use enco_core::*;
use rusqlite::{Connection, OptionalExtension, params};

/// A command in the background whose end its Session waits for.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct AwaitedCommand {
    /// The Session it belongs to.
    pub session: SessionId,
    /// The call that started it.
    pub call: CallId,
    pub command: BackgroundCommand,
}

impl FullNodeStore {
    /// The commands that `session` waits for, or every Session this node knows.
    pub(crate) async fn awaited_commands(
        &self,
        session: Option<SessionId>,
    ) -> Result<Vec<AwaitedCommand>, StoreError> {
        self.database
            .read(move |connection| awaited(connection, session))
            .await
    }

    /// Whether `session` was halted since `call`. The command that the call left running is then to
    /// stop, and the Session is not told that it ended.
    pub(crate) async fn halted_since(
        &self,
        session: SessionId,
        call: CallId,
    ) -> Result<bool, StoreError> {
        self.database
            .read(move |connection| halted_since(connection, session, call))
            .await
    }
}

/// Whether a halt of `session` came after `call`: the Session took it, or it waits in the Inbox.
///
/// It did not when the Log here says nothing of the call. A halt that waits here may be older than
/// such a call: the Session may have taken it and then made the call, and this node not have heard
/// of either yet.
pub(super) fn halted_since(
    connection: &Connection,
    session: SessionId,
    call: CallId,
) -> Result<bool, StoreError> {
    let took_one_since: Option<bool> = connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM log h
                           WHERE h.session_id=l.session_id AND (h.epoch,h.seq)>(l.epoch,l.seq)
                             AND json_extract(h.body,'$.event.body.kind')='halt')
             FROM log l WHERE l.session_id=? AND l.call=?
             ORDER BY l.epoch,l.seq LIMIT 1",
            [session.to_string(), call.to_string()],
            |row| row.get(0),
        )
        .optional()
        .backend()?;
    match took_one_since {
        Some(took_one) => Ok(took_one || subtree::halt_waits(connection, session)?),
        None => Ok(false),
    }
}

/// The commands that calls settled with, but for those that a halt stops and those whose end is in
/// the Log or the Inbox. That end has the ID of the call.
fn awaited(
    connection: &Connection,
    session: Option<SessionId>,
) -> Result<Vec<AwaitedCommand>, StoreError> {
    let of = if session.is_some() {
        "l.session_id=?1"
    } else {
        "?1 IS NULL"
    };
    let unended = connection
        .prepare(&format!(
            "SELECT l.session_id, l.call, json_extract(l.body,'$.background')
             FROM log l
             WHERE {of} AND json_extract(l.body,'$.background') IS NOT NULL
               AND NOT EXISTS(SELECT 1 FROM log e
                              WHERE e.event_id=l.call AND e.session_id=l.session_id)
               AND NOT EXISTS(SELECT 1 FROM inbox e
                              WHERE e.event_id=l.call AND e.session_id=l.session_id)"
        ))
        .backend()?
        .query_map(params![session.map(|session| session.to_string())], |row| {
            Ok(AwaitedCommand {
                session: rows::text(row, 0)?,
                call: rows::text(row, 1)?,
                command: rows::document(row, 2)?,
            })
        })
        .backend()?
        .collect::<Result<Vec<_>, _>>()
        .backend()?;
    let mut awaited = Vec::new();
    for command in unended {
        if !halted_since(connection, command.session, command.call)? {
            awaited.push(command);
        }
    }
    Ok(awaited)
}
