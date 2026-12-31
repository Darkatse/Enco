//! What this node's store says of the commands that a Session left running in the background.
//!
//! These are two questions. Which commands the Session waits for: those its calls settled with. And
//! whether a halt stops the command of a call: any halt after the call does, and so does the
//! archive of the Session, whatever the call settled with. Where the answer to a call was lost, the
//! Log does not say that a command goes on, and yet it may.
use super::{BackendResult, FullNodeStore, StoreError, rows, sessions, subtree};
use enco_core::*;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

/// A command in the background that has not ended yet, as far as this node knows.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OngoingBackgroundCommand {
    /// The Session it belongs to.
    pub session: SessionRef,
    /// The call that started it, whose ID is the ID of the command.
    pub call: CallId,
    /// Its command line, where it runs, since when, and where its output goes; in JSON its fields
    /// sit beside the others.
    #[serde(flatten)]
    pub command: BackgroundCommand,
}

impl FullNodeStore {
    /// The commands that `session` waits for, or every Session this node knows.
    pub(crate) async fn awaited_background_commands(
        &self,
        session: Option<SessionId>,
    ) -> Result<Vec<OngoingBackgroundCommand>, StoreError> {
        self.database
            .read(move |connection| awaited(connection, session))
            .await
    }

    /// Whether `session` was halted since `call`, or is archived, which halts it for good.
    ///
    /// The command that the call left running is then to stop, and the Session is not told that it
    /// ended.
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

/// Whether a halt of `session` came after `call`: the Session took it, it waits in the Inbox, or the
/// Session is archived.
///
/// An archive counts by itself. Only the node that holds the Session writes the halt it brings, so
/// that may never come here when the node is gone.
///
/// No other halt counts while the Log here says nothing of the call. One that waits here may be
/// older than such a call: the Session may have taken it and then made the call, and this node not
/// have heard of either yet.
pub(super) fn halted_since(
    connection: &Connection,
    session: SessionId,
    call: CallId,
) -> Result<bool, StoreError> {
    let record = sessions::committed(connection, session)?;
    if record.is_some_and(|record| record.archived_at.is_some()) {
        return Ok(true);
    }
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
) -> Result<Vec<OngoingBackgroundCommand>, StoreError> {
    // One condition for both would have SQLite go through the commands of every Session each time.
    let of = if session.is_some() {
        "l.session_id=?1"
    } else {
        "?1 IS NULL"
    };
    let unended = connection
        .prepare(&format!(
            "SELECT s.id, s.name, l.call, json_extract(l.body,'$.background')
             FROM log l JOIN sessions s ON s.id=l.session_id
             WHERE {of} AND json_extract(l.body,'$.background') IS NOT NULL
               AND NOT EXISTS(SELECT 1 FROM log e
                              WHERE e.event_id=l.call AND e.session_id=l.session_id)
               AND NOT EXISTS(SELECT 1 FROM inbox e
                              WHERE e.event_id=l.call AND e.session_id=l.session_id)"
        ))
        .backend()?
        .query_map(params![session.map(|session| session.to_string())], |row| {
            Ok(OngoingBackgroundCommand {
                session: SessionRef {
                    id: rows::text(row, 0)?,
                    name: rows::text(row, 1)?,
                },
                call: rows::text(row, 2)?,
                command: rows::document(row, 3)?,
            })
        })
        .backend()?
        .collect::<Result<Vec<_>, _>>()
        .backend()?;
    let mut awaited = Vec::new();
    for ongoing in unended {
        if !halted_since(connection, ongoing.session.id, ongoing.call)? {
            awaited.push(ongoing);
        }
    }
    Ok(awaited)
}
