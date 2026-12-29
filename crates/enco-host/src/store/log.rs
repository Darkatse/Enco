//! Reading a Session's Log, appended only by its commits, in structural order.
use super::{BackendResult, rows, sessions, signed};
use enco_core::*;
use enco_kernel::{ConsumedMessage, StoreError};
use rusqlite::{Connection, OptionalExtension, params};

/// The entries after `after`, or the whole Log; fails when there is no such Session.
pub(super) fn log(
    connection: &Connection,
    session: SessionId,
    after: Option<LogPos>,
) -> Result<Vec<Entry>, StoreError> {
    let position = after.unwrap_or(LogPos {
        epoch: Epoch(0),
        seq: Seq(0),
    });
    let entries = query_entries(
        connection,
        "SELECT epoch,seq,at,body
         FROM log
         WHERE session_id=? AND (epoch,seq)>(?,?)
         ORDER BY epoch,seq",
        params![
            session.to_string(),
            signed(position.epoch.0)?,
            signed(position.seq.0)?
        ],
    )?;
    if entries.is_empty() && sessions::root_of(connection, session)?.is_none() {
        return Err(StoreError::UnknownSession(session));
    }
    Ok(entries)
}

/// The entries a Session's commit in `epoch` appended, from the sequence number `first` through
/// `last`.
pub(super) fn entries_between(
    connection: &Connection,
    session: SessionId,
    epoch: Epoch,
    first: u64,
    last: u64,
) -> Result<Vec<Entry>, StoreError> {
    query_entries(
        connection,
        "SELECT epoch,seq,at,body
         FROM log
         WHERE session_id=? AND epoch=? AND seq BETWEEN ? AND ?
         ORDER BY seq",
        params![
            session.to_string(),
            signed(epoch.0)?,
            signed(first)?,
            signed(last)?
        ],
    )
}

pub(super) fn log_before(
    connection: &Connection,
    session: SessionId,
    before: Option<LogPos>,
    limit: usize,
) -> Result<Vec<Entry>, StoreError> {
    let limit = i64::try_from(limit).backend()?;
    // The bound is its own statement: behind `? IS NULL OR`, SQLite could not seek to it in the
    // key and would scan from the end of the Session's Log on every page.
    let mut entries = match before {
        None => query_entries(
            connection,
            "SELECT epoch,seq,at,body
             FROM log
             WHERE session_id=?
             ORDER BY epoch DESC, seq DESC
             LIMIT ?",
            params![session.to_string(), limit],
        ),
        Some(before) => query_entries(
            connection,
            "SELECT epoch,seq,at,body
             FROM log
             WHERE session_id=? AND (epoch,seq)<(?,?)
             ORDER BY epoch DESC, seq DESC
             LIMIT ?",
            params![
                session.to_string(),
                signed(before.epoch.0)?,
                signed(before.seq.0)?,
                limit
            ],
        ),
    }?;
    entries.reverse();
    Ok(entries)
}

/// The entry at `pos`, if the Log has one there.
pub(super) fn log_entry(
    connection: &Connection,
    session: SessionId,
    pos: LogPos,
) -> Result<Option<Entry>, StoreError> {
    // SQLite stores signed integers, so no Log holds a position beyond them.
    let (Ok(epoch), Ok(seq)) = (i64::try_from(pos.epoch.0), i64::try_from(pos.seq.0)) else {
        return Ok(None);
    };
    connection
        .query_row(
            "SELECT epoch,seq,at,body
             FROM log
             WHERE session_id=? AND epoch=? AND seq=?",
            params![session.to_string(), epoch, seq],
            rows::entry,
        )
        .optional()
        .backend()
}

/// The Sessions whose Logs here record that they took the input `event`.
pub(super) fn takers(
    connection: &Connection,
    event: EventId,
) -> Result<Vec<SessionId>, StoreError> {
    connection
        .prepare("SELECT session_id FROM log WHERE event_id=?")
        .backend()?
        .query_map([event.to_string()], |row| rows::text(row, 0))
        .backend()?
        .collect::<Result<_, _>>()
        .backend()
}

fn query_entries(
    connection: &Connection,
    sql: &str,
    params: impl rusqlite::Params,
) -> Result<Vec<Entry>, StoreError> {
    connection
        .prepare(sql)
        .backend()?
        .query_map(params, rows::entry)
        .backend()?
        .collect::<Result<Vec<_>, _>>()
        .backend()
}

/// Where each Session that was given it consumed the message with this protocol ID, from this
/// conversation of `account`.
///
/// Protocols keep message IDs unique within a conversation, so at most one input matches in each.
pub(super) fn consumed_message(
    connection: &Connection,
    account: &ChannelAccount,
    conversation: &str,
    message: &str,
) -> Result<Vec<ConsumedMessage>, StoreError> {
    connection
        .prepare(
            "SELECT session_id,epoch,seq,json_extract(body,'$.event.source.owner')
             FROM log
             WHERE account=?
               AND json_extract(body,'$.event.body.kind')='user_message'
               AND json_extract(body,'$.event.source.conversation')=?
               AND json_extract(body,'$.event.source.message')=?",
        )
        .backend()?
        .query_map(params![account.as_str(), conversation, message], |r| {
            Ok(ConsumedMessage {
                session: rows::text(r, 0)?,
                pos: LogPos {
                    epoch: Epoch(rows::unsigned(r, 1)?),
                    seq: Seq(rows::unsigned(r, 2)?),
                },
                owner: r.get(3)?,
            })
        })
        .backend()?
        .collect::<Result<_, _>>()
        .backend()
}
