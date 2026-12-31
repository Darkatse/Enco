//! Accepting inputs, each once by its ID and its Session, with the connection state that read them,
//! and what waits here for the nodes that hold their Sessions.
//!
//! An input may point at something in the tree: a Session, an entry to go back to, a schedule.
//! While it waits, that is there: it is accepted only where that is, goes only to a node that has
//! all the sending node has of the tree, and leaves the Inbox with what a takeover left out of the
//! tree.
//!
//! An input goes from node to node, and each keeps it until its copy of the tree shows it consumed.
//! So one that came from a node is never given back to it.
use super::{
    BackendResult, background,
    changes::SessionTransaction,
    connections,
    database::Database,
    encode, log, rows, schedules, sessions, signed, subtree,
    tree_commits::{self, AcceptedOn},
};
use enco_core::*;
use enco_kernel::{Accepted, ConnectionWrite, StoreError};
use rusqlite::{Connection, params};

pub(super) fn accept(
    database: &mut Database,
    events: &[Event],
    write: Option<&ConnectionWrite>,
) -> Result<Vec<Accepted>, StoreError> {
    let events = encode_events(events)?;
    let mut tx = database.session_transaction()?;
    let events = events_in(&mut tx, &events, None)?;
    if let Some(write) = write {
        connections::write_as_holder(&mut tx, write)?;
    }
    tx.commit()?;
    Ok(events)
}

/// Accept `events`, which wait at `from`, another node, `on` its copy of their tree; none when that
/// copy has something this node does not.
pub(super) fn handed_over(
    database: &mut Database,
    from: NodeId,
    on: AcceptedOn,
    events: &[Event],
) -> Result<Option<Vec<Accepted>>, StoreError> {
    let events = encode_events(events)?;
    let mut tx = database.session_transaction()?;
    if !tree_commits::covers(&tx, on)? {
        return Ok(None);
    }
    let accepted = events_in(&mut tx, &events, Some(from))?;
    tx.commit()?;
    Ok(Some(accepted))
}

/// An Event with its stored document, encoded before the transaction that writes it.
pub(super) struct Encoded<'a> {
    pub event: &'a Event,
    pub document: String,
}

pub(super) fn encode_events(events: &[Event]) -> Result<Vec<Encoded<'_>>, StoreError> {
    events
        .iter()
        .map(|event| {
            Ok(Encoded {
                event,
                document: encode(event)?,
            })
        })
        .collect()
}

/// The Inbox's single write function, reused by owners that accept inputs together with their
/// own state transition.
///
/// An Event is written once by its ID and its Session, whichever node holds that: it waits here
/// until this node's Log of the Session shows it consumed. An archived Session gets nothing but the
/// halt its archive brings, and no other Session gets that. An Event naming a schedule, a reminder
/// or an owner's cancel, is written only while that schedule is active in the effective view, so no
/// reminder follows an accepted cancel and a schedule is cancelled once. The end of a command is
/// written unless the Session was halted since the call that started it, so a command that a halt
/// stops wakes no one. A backtrack to an entry is written only while the Log here has that entry: a
/// takeover may leave out the end of the Log.
///
/// The node that holds a tree passes the halt of a subtree down in the same transaction, so the
/// subtree stops as one, wherever the halt was asked for.
///
/// `came_from` is the node that gave them to this one; none when they are accepted here first.
pub(super) fn events_in(
    tx: &mut SessionTransaction<'_>,
    events: &[Encoded<'_>],
    came_from: Option<NodeId>,
) -> Result<Vec<Accepted>, StoreError> {
    events
        .iter()
        .map(|Encoded { event, document }| {
            match (
                sessions::is_archived(tx, event.session)?,
                event.is_archive_halt(),
            ) {
                (true, false) => return Ok(Accepted::Archived),
                (false, true) => return Ok(Accepted::NotArchived),
                (true, true) | (false, false) => {}
            }
            if accepted(tx, event.session, event.id)? {
                return Ok(Accepted::Duplicate);
            }
            if let Some(schedule) = event.body.schedule()
                && schedules::effective(tx, event.session)?
                    .get(schedule)
                    .is_none_or(|schedule| schedule.state != ScheduleState::Active)
            {
                return Ok(Accepted::Inactive);
            }
            if let Some(call) = event.body.background_command()
                && background::halted_since(tx, event.session, call)?
            {
                return Ok(Accepted::Inactive);
            }
            if let Some(to) = event.body.goes_back_to()
                && log::log_entry(tx, event.session, to)?
                    .is_none_or(|entry| !entry.body.can_be_gone_back_to())
            {
                return Ok(Accepted::NothingToGoBackTo);
            }
            tx.execute(
                "INSERT INTO inbox(event_id,session_id,event,came_from) VALUES (?,?,?,?)",
                params![
                    event.id.to_string(),
                    event.session.to_string(),
                    document,
                    came_from.map(|node| node.to_string())
                ],
            )
            .backend()?;
            tx.inbox_changed(event.session);
            if let Some(root) = sessions::root_of(tx, event.session)? {
                tx.tree_changed(root);
            }
            if event.halts_subtree() && sessions::holds(tx, event.session)? {
                subtree::pass_down(tx, event)?;
            }
            Ok(Accepted::New)
        })
        .collect()
}

/// Take the input `event` of `session` out of this node's Inbox, if it waits there.
pub(super) fn remove(
    connection: &Connection,
    session: SessionId,
    event: EventId,
) -> Result<(), StoreError> {
    connection
        .execute(
            "DELETE FROM inbox WHERE event_id=? AND session_id=?",
            [event.to_string(), session.to_string()],
        )
        .backend()?;
    Ok(())
}

/// The input `event` as it waits here, for each Session that has yet to take it.
pub(super) fn waiting(connection: &Connection, event: EventId) -> Result<Vec<Event>, StoreError> {
    connection
        .prepare("SELECT event FROM inbox WHERE event_id=?")
        .backend()?
        .query_map([event.to_string()], |row| rows::document(row, 0))
        .backend()?
        .collect::<Result<_, _>>()
        .backend()
}

/// Whether any Session was given the input `event`, by what this node has: it waits here, or a Log
/// records that it was consumed.
pub(super) fn given(connection: &Connection, event: EventId) -> Result<bool, StoreError> {
    connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM inbox WHERE event_id=?1)
                 OR EXISTS(SELECT 1 FROM log WHERE event_id=?1)",
            [event.to_string()],
            |row| row.get(0),
        )
        .backend()
}

/// Take every input that waits here for the tree of `root` out of the Inbox; they come in the order
/// they were accepted.
pub(super) fn take_waiting(
    connection: &Connection,
    root: SessionId,
) -> Result<Vec<Event>, StoreError> {
    let waiting = waiting_inputs(connection, root, None, None)?.into_iter();
    let waiting: Vec<_> = waiting.map(|(_, event)| event).collect();
    for event in &waiting {
        remove(connection, event.session, event.id)?;
    }
    Ok(waiting)
}

/// Inputs that wait here, in the order they were accepted, each with its number in that order.
///
/// No number is ever given twice.
pub(super) type WaitingInputs = Vec<(u64, Event)>;

/// The trees for which inputs wait here, whichever nodes hold them, by their roots.
pub(super) fn waiting_trees(connection: &Connection) -> Result<Vec<SessionId>, StoreError> {
    connection
        .prepare("SELECT DISTINCT s.root FROM inbox i JOIN sessions s ON s.id=i.session_id")
        .backend()?
        .query_map([], |row| rows::text(row, 0))
        .backend()?
        .collect::<Result<_, _>>()
        .backend()
}

/// The inputs that wait here for the tree of `root`, whichever node holds it, after the one
/// numbered `after` or from the first.
///
/// Those that came from `but_from` are left out: it has them.
pub(super) fn waiting_inputs(
    connection: &Connection,
    root: SessionId,
    after: Option<u64>,
    but_from: Option<NodeId>,
) -> Result<WaitingInputs, StoreError> {
    // The first number is one.
    let after = signed(after.unwrap_or(0))?;
    connection
        .prepare(
            "SELECT i.order_no,i.event FROM inbox i JOIN sessions s ON s.id=i.session_id
             WHERE s.root=?1 AND i.order_no>?2 AND (?3 IS NULL OR i.came_from IS NOT ?3)
             ORDER BY i.order_no",
        )
        .backend()?
        .query_map(
            params![
                root.to_string(),
                after,
                but_from.map(|node| node.to_string())
            ],
            |row| Ok((rows::unsigned(row, 0)?, rows::document(row, 1)?)),
        )
        .backend()?
        .collect::<Result<_, _>>()
        .backend()
}

/// Whether the input `event` was accepted for `session` before: it waits in the Session's Inbox, or
/// the Session's Log records that it was consumed.
pub(super) fn accepted(
    connection: &Connection,
    session: SessionId,
    event: EventId,
) -> Result<bool, StoreError> {
    connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM inbox WHERE event_id=?1 AND session_id=?2)
                 OR EXISTS(SELECT 1 FROM log WHERE event_id=?1 AND session_id=?2)",
            [event.to_string(), session.to_string()],
            |row| row.get(0),
        )
        .backend()
}
