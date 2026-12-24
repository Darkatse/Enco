//! Session rows, each the fold of its creation record, its archive and its own Log.
//!
//! A root's creation and archive are the control plane's records, which its row follows; a
//! child's are its parent's. The Round reads the committed view; every other reader reads the
//! effective one, with the pending commands applied, and the registration's admission every view
//! in between.
use super::{BackendResult, accept, rows, signed};
use crate::sqlite::timestamp;
use enco_core::*;
use enco_kernel::{Accepted, SessionArchived, StoreError};
use enco_space::{Archive, Control, NodeSession, NodeSessionWrite, NodeSessions};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use std::collections::{BTreeMap, BTreeSet};

const COLUMNS: &str = "s.id,s.name,s.created_at,s.binding_node,s.binding_epoch,s.profile,
    s.working_dir_node,s.working_dir_path,p.id,p.name,s.archived_at";
const FROM: &str = "sessions s LEFT JOIN sessions p ON p.id = s.parent";

/// Every Session in its effective view.
pub(super) fn all(connection: &Connection) -> Result<Vec<SessionRecord>, StoreError> {
    effective_all(connection, committed_all(connection)?)
}

/// The profiles named by a view of an unarchived Session that its Rounds may come to read, each
/// with those Sessions.
///
/// They are its committed view and that view after each pending Event: the actor consumes them in
/// Inbox order, a prefix at a time.
pub(super) fn profiles_in_use(
    connection: &Connection,
) -> Result<BTreeMap<ProfileName, Vec<SessionName>>, StoreError> {
    let sessions = select(
        connection,
        &format!("SELECT {COLUMNS} FROM {FROM} WHERE s.archived_at IS NULL ORDER BY s.rowid"),
        [],
    )?;
    let mut in_use: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for mut session in sessions {
        let name = session.name.clone();
        let mut profiles = BTreeSet::from([session.profile.clone()]);
        for event in pending(connection, session.id)? {
            session.consume(&event.body);
            profiles.insert(session.profile.clone());
        }
        for profile in profiles {
            in_use.entry(profile).or_default().push(name.clone());
        }
    }
    Ok(in_use)
}

/// A Session's committed row and its ancestors', nearest first.
pub(super) fn lineage(
    connection: &Connection,
    id: SessionId,
) -> Result<(SessionRecord, Vec<SessionRecord>), StoreError> {
    let session = recorded(connection, id)?;
    let mut ancestors = Vec::new();
    let mut parent = session.parent.as_ref().map(|parent| parent.id);
    while let Some(id) = parent {
        let ancestor = recorded(connection, id)?;
        parent = ancestor.parent.as_ref().map(|parent| parent.id);
        ancestors.push(ancestor);
    }
    Ok((session, ancestors))
}

/// Every Session's materialized row, in creation order.
fn committed_all(connection: &Connection) -> Result<Vec<SessionRecord>, StoreError> {
    select(
        connection,
        &format!("SELECT {COLUMNS} FROM {FROM} ORDER BY s.rowid"),
        [],
    )
}

pub(super) fn children(
    connection: &Connection,
    parent: SessionId,
) -> Result<Vec<SessionRecord>, StoreError> {
    let rows = select(
        connection,
        &format!(
            "SELECT {COLUMNS} FROM {FROM} WHERE s.parent=? AND s.archived_at IS NULL ORDER BY s.rowid"
        ),
        [parent.to_string()],
    )?;
    effective_all(connection, rows)
}

/// The unarchived Session with this name, in its effective view.
pub(super) fn named(
    connection: &Connection,
    name: &str,
) -> Result<Option<SessionRecord>, StoreError> {
    connection
        .query_row(
            &format!("SELECT {COLUMNS} FROM {FROM} WHERE s.name=? AND s.archived_at IS NULL"),
            [name],
            rows::session,
        )
        .optional()
        .backend()?
        .map(|row| effective(connection, row))
        .transpose()
}

/// The archived Sessions that had this name here, in creation order.
pub(super) fn archived_named(
    connection: &Connection,
    name: &str,
) -> Result<Vec<SessionId>, StoreError> {
    connection
        .prepare("SELECT id FROM sessions WHERE name=? AND archived_at IS NOT NULL ORDER BY rowid")
        .backend()?
        .query_map([name], |row| rows::text(row, 0))
        .backend()?
        .collect::<Result<_, _>>()
        .backend()
}

/// A Session's effective view: its committed row with its pending commands applied.
pub(super) fn get(
    connection: &Connection,
    id: SessionId,
) -> Result<Option<SessionRecord>, StoreError> {
    committed(connection, id)?
        .map(|row| effective(connection, row))
        .transpose()
}

/// A Session's committed view: the materialized row.
pub(super) fn committed(
    connection: &Connection,
    id: SessionId,
) -> Result<Option<SessionRecord>, StoreError> {
    connection
        .query_row(
            &format!("SELECT {COLUMNS} FROM {FROM} WHERE s.id=?"),
            [id.to_string()],
            rows::session,
        )
        .optional()
        .backend()
}

fn select(
    connection: &Connection,
    sql: &str,
    params: impl rusqlite::Params,
) -> Result<Vec<SessionRecord>, StoreError> {
    connection
        .prepare(sql)
        .backend()?
        .query_map(params, rows::session)
        .backend()?
        .collect::<Result<Vec<_>, _>>()
        .backend()
}

/// The same fold that commits a consumed command, continued over the pending Inbox in order.
fn effective(connection: &Connection, mut row: SessionRecord) -> Result<SessionRecord, StoreError> {
    for event in pending(connection, row.id)? {
        row.consume(&event.body);
    }
    Ok(row)
}

fn effective_all(
    connection: &Connection,
    rows: Vec<SessionRecord>,
) -> Result<Vec<SessionRecord>, StoreError> {
    rows.into_iter()
        .map(|row| effective(connection, row))
        .collect()
}

/// Write a row folded from a creation record.
fn materialize(tx: &Transaction<'_>, row: &SessionRecord) -> Result<(), StoreError> {
    tx.execute(
        "INSERT INTO sessions(id,name,created_at,binding_node,binding_epoch,profile,working_dir_node,working_dir_path,parent)
         VALUES (?,?,?,?,?,?,?,?,?)",
        params![
            row.id.to_string(),
            row.name.as_str(),
            timestamp(row.created_at),
            row.binding.node.to_string(),
            signed(row.binding.epoch.0)?,
            row.profile.as_str(),
            row.working_dir.node.to_string(),
            row.working_dir.path_str(),
            row.parent.as_ref().map(|parent| parent.id.to_string()),
        ],
    )
    .backend()?;
    Ok(())
}

/// Fold facts the Session's commit appends into its row.
pub(super) fn apply(
    tx: &Transaction<'_>,
    session: SessionId,
    entries: &[Entry],
) -> Result<(), StoreError> {
    let before = recorded(tx, session)?;
    let mut row = before.clone();
    for entry in entries {
        row.apply(&entry.body);
    }
    if row != before {
        tx.execute(
            "UPDATE sessions SET profile=?,working_dir_node=?,working_dir_path=? WHERE id=?",
            params![
                row.profile.as_str(),
                row.working_dir.node.to_string(),
                row.working_dir.path_str(),
                session.to_string()
            ],
        )
        .backend()?;
    }
    Ok(())
}

/// A child's row, from the creation record its parent's commit appends in the same transaction.
///
/// The parent must have no halt waiting. It is then unarchived and its actor alone names its
/// children, in call order, so the name is free; the unique index on unarchived names holds it.
pub(super) fn create_child(tx: &Transaction<'_>, creation: &Creation) -> Result<(), StoreError> {
    materialize(tx, &SessionRecord::created(creation))
}

/// Make this node's rows follow `control`, in the transaction that applied it.
///
/// A root the control plane archived takes its unarchived subtree with it, and an unarchived root
/// created to run here gets its row from its creation record.
pub(super) fn align(
    tx: &Transaction<'_>,
    node: NodeId,
    control: &Control,
) -> Result<(), StoreError> {
    let sessions = node_sessions(tx, node)?;
    for write in enco_space::align(control, &sessions) {
        match write {
            NodeSessionWrite::Archive { archive, sessions } => {
                archive_rows(tx, &archive, &sessions)?
            }
            NodeSessionWrite::Materialize(root) => {
                materialize(tx, &SessionRecord::created(root.creation()))?;
            }
        }
    }
    Ok(())
}

/// Give each of `sessions` the halt `archive` brings, and archive its row, which frees its name.
///
/// They are the unarchived Sessions the archive takes.
fn archive_rows(
    tx: &Transaction<'_>,
    archive: &Archive,
    sessions: &[SessionId],
) -> Result<(), StoreError> {
    let halts: Vec<_> = sessions
        .iter()
        .map(|session| archive.halt(*session))
        .collect();
    write_halts(tx, &halts)?;
    for session in sessions {
        tx.execute(
            "UPDATE sessions SET archived_at=? WHERE id=?",
            params![timestamp(archive.at), session.to_string()],
        )
        .backend()?;
    }
    Ok(())
}

/// Write `halts` through the Inbox's write function. Each is new and for an unarchived Session, so
/// the Inbox takes every one.
fn write_halts(tx: &Transaction<'_>, halts: &[Event]) -> Result<(), StoreError> {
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

/// Alignment's view of every Session materialized on `node`: its parent, and whether it is archived.
pub(super) fn node_sessions(
    connection: &Connection,
    node: NodeId,
) -> Result<NodeSessions, StoreError> {
    let entries = connection
        .prepare("SELECT id, parent, archived_at IS NOT NULL FROM sessions")
        .backend()?
        .query_map([], |row| {
            let entry = NodeSession {
                parent: crate::sqlite::optional_text(row, 1)?,
                archived: row.get(2)?,
            };
            Ok((rows::text(row, 0)?, entry))
        })
        .backend()?
        .collect::<Result<Vec<_>, _>>()
        .backend()?;
    Ok(NodeSessions::new(node, entries))
}

/// The Sessions archived on this node with `root`, root first: each Session of its subtree that
/// holds the halt that archive brought.
///
/// A halt is never removed, so this reads the same at any later time.
pub(super) fn archived_with_root(
    connection: &Connection,
    node: NodeId,
    root: SessionId,
) -> Result<Vec<SessionRef>, StoreError> {
    let mut archived = Vec::new();
    for session in node_sessions(connection, node)?.subtree(root) {
        if accept::accepted(connection, EventId::archive_halt(root, session))? {
            archived.push(session);
        }
    }
    references(connection, &archived)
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

/// The archived Sessions on this node that have not taken the halt of their archive.
///
/// That halt is the last input an archived Session accepts, and taking it takes every input before
/// it: whatever waits there, the halt does too.
pub(super) fn archived_to_halt(connection: &Connection) -> Result<Vec<SessionId>, StoreError> {
    connection
        .prepare(
            "SELECT DISTINCT i.session_id FROM inbox i JOIN sessions s ON s.id = i.session_id
             WHERE s.archived_at IS NOT NULL",
        )
        .backend()?
        .query_map([], |row| rows::text(row, 0))
        .backend()?
        .collect::<Result<_, _>>()
        .backend()
}

/// The committed row of a Session that must exist.
fn recorded(connection: &Connection, session: SessionId) -> Result<SessionRecord, StoreError> {
    committed(connection, session)?.ok_or(StoreError::UnknownSession(session))
}

/// Halt the unarchived subtree under `top` in one commit; returns it top first, or that `top` is
/// archived.
///
/// `top` receives the halt from `source`, and its descendants from their parent.
pub(super) fn halt_subtree(
    connection: &mut Connection,
    node: NodeId,
    top: SessionId,
    source: &EventSource,
    by: Option<SessionRef>,
    at: DateTime<Utc>,
) -> Result<Result<Vec<SessionRef>, SessionArchived>, StoreError> {
    let tx = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .backend()?;
    let row = recorded(&tx, top)?;
    if row.archived_at.is_some() {
        return Ok(Err(SessionArchived::here(row.reference())));
    }
    let halt = Halt {
        root: row.reference(),
        by,
    };
    let sessions = node_sessions(&tx, node)?.unarchived_subtree(top);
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
    write_halts(&tx, &halts)?;
    let halted = references(&tx, &sessions)?;
    tx.commit().backend()?;
    Ok(Ok(halted))
}

/// Archive a child with its unarchived subtree in one commit; returns it child first, or that the
/// child was archived already.
///
/// The one archive recorded for the child archives its whole subtree: the rows follow it at
/// once, so their names are free as soon as it commits.
pub(super) fn archive_child(
    connection: &mut Connection,
    node: NodeId,
    child: SessionId,
    by: Option<SessionRef>,
    at: DateTime<Utc>,
) -> Result<Result<Vec<SessionRef>, SessionArchived>, StoreError> {
    let tx = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .backend()?;
    let row = recorded(&tx, child)?;
    if row.archived_at.is_some() {
        return Ok(Err(SessionArchived::here(row.reference())));
    }
    tx.execute(
        "INSERT INTO child_archives(session_id,at) VALUES (?,?)",
        params![child.to_string(), timestamp(at)],
    )
    .backend()?;
    let sessions = node_sessions(&tx, node)?.unarchived_subtree(child);
    let top = row.reference();
    archive_rows(&tx, &Archive { top, by, at }, &sessions)?;
    let archived = references(&tx, &sessions)?;
    tx.commit().backend()?;
    Ok(Ok(archived))
}

/// Each of `sessions` with its name, in the order given.
fn references(
    connection: &Connection,
    sessions: &[SessionId],
) -> Result<Vec<SessionRef>, StoreError> {
    sessions
        .iter()
        .map(|session| Ok(recorded(connection, *session)?.reference()))
        .collect()
}

/// Stop reading the Log as soon as the fold has every fact; the newest entries decide them.
pub(super) fn child_state(
    connection: &Connection,
    child: SessionId,
) -> Result<ChildState, StoreError> {
    let mut fold = ChildStateFold::default();
    for event in pending(connection, child)?.iter().rev() {
        if fold.input(event).is_break() {
            return Ok(fold.finish());
        }
    }
    let mut query = connection
        .prepare("SELECT body FROM log WHERE session_id=? ORDER BY epoch DESC, seq DESC")
        .backend()?;
    let mut entries = query.query([child.to_string()]).backend()?;
    while let Some(row) = entries.next().backend()? {
        let body: EntryBody = rows::document(row, 0).backend()?;
        if fold.entry(&body).is_break() {
            break;
        }
    }
    Ok(fold.finish())
}

/// Unconsumed Inbox rows in delivery order; only a commit consumes them.
pub(super) fn pending(
    connection: &Connection,
    session: SessionId,
) -> Result<Vec<Event>, StoreError> {
    let mut query = connection
        .prepare(
            "SELECT event
             FROM inbox
             WHERE session_id=?
             ORDER BY order_no",
        )
        .backend()?;
    query
        .query_map([session.to_string()], |r| rows::document(r, 0))
        .backend()?
        .collect::<Result<Vec<_>, _>>()
        .backend()
}
