//! Session rows, each the fold of its creation record, its archive and its own Log.
//!
//! A root's creation and archive are the control plane's records, which its row follows; a
//! child's are its parent's. The Round reads the committed view; every other reader reads the
//! effective one, with the pending commands applied, and the registration's admission every view
//! in between.
use super::{accept, backend, rows, signed};
use crate::sqlite::timestamp;
use enco_core::*;
use enco_kernel::{Accepted, SessionViews, StoreError};
use enco_space::{Control, NodeSession, NodeSessionWrite, NodeSessions};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};

const COLUMNS: &str = "s.id,s.name,s.created_at,s.binding_node,s.binding_epoch,s.profile,
    s.working_dir_node,s.working_dir_path,p.id,p.name,s.archived_at";
const FROM: &str = "sessions s LEFT JOIN sessions p ON p.id = s.parent";

/// Every Session in its effective view.
pub(super) fn all(connection: &Connection) -> Result<Vec<SessionRecord>, StoreError> {
    effective_all(connection, committed_all(connection)?)
}

/// Every unarchived Session with the views ahead of its committed one.
pub(super) fn views(connection: &Connection) -> Result<Vec<SessionViews>, StoreError> {
    select(
        connection,
        &format!("SELECT {COLUMNS} FROM {FROM} WHERE s.archived_at IS NULL ORDER BY s.rowid"),
        [],
    )?
    .into_iter()
    .map(|committed| {
        Ok(SessionViews {
            ahead: ahead(connection, &committed)?,
            committed,
        })
    })
    .collect()
}

/// A Session's committed row and its ancestors', nearest first.
pub(super) fn lineage(
    connection: &Connection,
    id: SessionId,
) -> Result<(SessionRecord, Vec<SessionRecord>), StoreError> {
    let row = |id| committed(connection, id)?.ok_or(StoreError::UnknownSession(id));
    let session = row(id)?;
    let mut ancestors = Vec::new();
    let mut parent = session.parent.as_ref().map(|parent| parent.id);
    while let Some(id) = parent {
        let ancestor = row(id)?;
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
        .map_err(backend)?
        .map(|row| effective(connection, row))
        .transpose()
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
        .map_err(backend)
}

fn select(
    connection: &Connection,
    sql: &str,
    params: impl rusqlite::Params,
) -> Result<Vec<SessionRecord>, StoreError> {
    connection
        .prepare(sql)
        .map_err(backend)?
        .query_map(params, rows::session)
        .map_err(backend)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(backend)
}

/// The same fold that commits a consumed command, continued over the pending Inbox in order.
fn effective(connection: &Connection, mut row: SessionRecord) -> Result<SessionRecord, StoreError> {
    for event in pending(connection, row.id)? {
        row.consume(&event.body);
    }
    Ok(row)
}

/// The same fold as `effective`, keeping the row after each pending Event: every committed view
/// the Session may come to read.
fn ahead(
    connection: &Connection,
    committed: &SessionRecord,
) -> Result<Vec<SessionRecord>, StoreError> {
    let mut row = committed.clone();
    Ok(pending(connection, row.id)?
        .iter()
        .map(|event| {
            row.consume(&event.body);
            row.clone()
        })
        .collect())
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
    .map_err(backend)?;
    Ok(())
}

/// Fold facts the Session's commit appends into its row.
pub(super) fn apply(
    tx: &Transaction<'_>,
    session: SessionId,
    entries: &[Entry],
) -> Result<(), StoreError> {
    let before = committed(tx, session)?.ok_or(StoreError::UnknownSession(session))?;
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
        .map_err(backend)?;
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
/// A root the control plane archived takes its unarchived subtree with it: each Session gets the
/// halt that archive brings, through the Inbox's write function, and its row is archived. An
/// unarchived root created to run here gets its row from its creation record.
pub(super) fn align(
    tx: &Transaction<'_>,
    node: NodeId,
    control: &Control,
) -> Result<(), StoreError> {
    let sessions = node_sessions(tx, node)?;
    for write in enco_space::align(control, &sessions) {
        match write {
            NodeSessionWrite::Archive(archived) => {
                let halt = [archived.halt()];
                let accepted = accept::events_in(tx, &accept::encode_events(&halt)?)?;
                // The row was unarchived and an archive brings one halt, so the Inbox takes it.
                if accepted != [Accepted::New] {
                    return Err(backend(format!(
                        "session {} did not take the halt of its root's archive: {accepted:?}",
                        archived.session
                    )));
                }
                archive(tx, archived.session, archived.at)?;
            }
            NodeSessionWrite::Materialize(root) => {
                materialize(tx, &SessionRecord::created(root.creation()))?;
            }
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
        .map_err(backend)?
        .query_map([], |row| {
            let entry = NodeSession {
                parent: crate::sqlite::optional_text(row, 1)?,
                archived: row.get(2)?,
            };
            Ok((rows::text(row, 0)?, entry))
        })
        .map_err(backend)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(backend)?;
    Ok(NodeSessions::new(node, entries))
}

/// Archive one row, which frees its name.
fn archive(tx: &Transaction<'_>, session: SessionId, at: DateTime<Utc>) -> Result<(), StoreError> {
    tx.execute(
        "UPDATE sessions SET archived_at=? WHERE id=?",
        params![timestamp(at), session.to_string()],
    )
    .map_err(backend)?;
    Ok(())
}

/// The Sessions archived on this node with `root`, root first: each Session of its subtree that
/// holds the halt that archive brought.
///
/// A halt is never removed, so this reads the same at any later time.
pub(super) fn archived_with_root(
    connection: &Connection,
    root: SessionId,
) -> Result<Vec<SessionRef>, StoreError> {
    let subtree = references(
        connection,
        "WITH RECURSIVE subtree(id, depth) AS (
            SELECT id, 0 FROM sessions WHERE id=?
            UNION ALL SELECT s.id, p.depth+1 FROM sessions s JOIN subtree p ON s.parent=p.id
         ) SELECT s.id, s.name FROM subtree JOIN sessions s USING (id)
           ORDER BY subtree.depth, s.rowid",
        [root.to_string()],
    )?;
    let mut archived = Vec::new();
    for session in subtree {
        if accept::accepted(connection, EventId::archive_halt(root, session.id))? {
            archived.push(session);
        }
    }
    Ok(archived)
}

/// The Sessions on this node for which a halt waits in the Inbox, in creation order.
pub(super) fn halted(connection: &Connection) -> Result<Vec<SessionRef>, StoreError> {
    references(
        connection,
        "SELECT s.id, s.name FROM sessions s
         WHERE EXISTS (SELECT 1 FROM inbox i WHERE i.session_id = s.id
                       AND json_extract(i.event, '$.body.kind') = 'halt')
         ORDER BY s.rowid",
        [],
    )
}

/// The Sessions a query selects, by identity and name.
fn references(
    connection: &Connection,
    sql: &str,
    params: impl rusqlite::Params,
) -> Result<Vec<SessionRef>, StoreError> {
    connection
        .prepare(sql)
        .map_err(backend)?
        .query_map(params, |row| {
            Ok(SessionRef {
                id: rows::text(row, 0)?,
                name: rows::text(row, 1)?,
            })
        })
        .map_err(backend)?
        .collect::<Result<_, _>>()
        .map_err(backend)
}

/// Accept `halt` for every Session of the unarchived subtree under `top`; returns them top
/// first, none when `top` is archived.
fn halt_unarchived(
    tx: &Transaction<'_>,
    top: SessionId,
    source: &EventSource,
    halt: &Halt,
    at: DateTime<Utc>,
) -> Result<Vec<SessionRef>, StoreError> {
    let sessions = references(
        tx,
        "WITH RECURSIVE subtree(id, depth) AS (
            SELECT id, 0 FROM sessions WHERE id=? AND archived_at IS NULL
            UNION ALL SELECT s.id, p.depth+1 FROM sessions s JOIN subtree p ON s.parent=p.id
                WHERE s.archived_at IS NULL
         ) SELECT s.id, s.name FROM subtree JOIN sessions s USING (id)
           ORDER BY subtree.depth, s.rowid",
        [top.to_string()],
    )?;
    let events = sessions
        .iter()
        .map(|session| Event {
            id: EventId::new(),
            session: session.id,
            source: if session.id == top {
                source.clone()
            } else {
                EventSource::Parent
            },
            body: EventBody::Halt(halt.clone()),
            received_at: at,
        })
        .collect::<Vec<_>>();
    accept::events_in(tx, &accept::encode_events(&events)?)?;
    Ok(sessions)
}

/// Halt the unarchived subtree under `top` in one commit; returns it top first.
pub(super) fn halt_subtree(
    connection: &mut Connection,
    top: SessionId,
    source: &EventSource,
    halt: &Halt,
    at: DateTime<Utc>,
) -> Result<Vec<SessionRef>, StoreError> {
    let tx = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(backend)?;
    committed(&tx, top)?.ok_or(StoreError::UnknownSession(top))?;
    let halted = halt_unarchived(&tx, top, source, halt, at)?;
    tx.commit().map_err(backend)?;
    Ok(halted)
}

/// Halt a child's unarchived subtree and archive it in the same commit; returns it child first.
///
/// The one archive recorded for the child archives its whole subtree: the rows follow it at
/// once, so their names are free as soon as it commits.
pub(super) fn archive_child(
    connection: &mut Connection,
    child: SessionId,
    source: &EventSource,
    halt: &Halt,
    at: DateTime<Utc>,
) -> Result<Vec<SessionRef>, StoreError> {
    let tx = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(backend)?;
    let row = committed(&tx, child)?.ok_or(StoreError::UnknownSession(child))?;
    if row.parent.is_none() {
        return Err(backend(format!(
            "session {} is a root, which the control plane archives",
            row.name
        )));
    }
    let halted = halt_unarchived(&tx, child, source, halt, at)?;
    if !halted.is_empty() {
        tx.execute(
            "INSERT INTO child_archives(session_id,at) VALUES (?,?)",
            params![child.to_string(), timestamp(at)],
        )
        .map_err(backend)?;
        for session in &halted {
            archive(&tx, session.id, at)?;
        }
    }
    tx.commit().map_err(backend)?;
    Ok(halted)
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
        .map_err(backend)?;
    let mut entries = query.query([child.to_string()]).map_err(backend)?;
    while let Some(row) = entries.next().map_err(backend)? {
        let body: EntryBody = rows::document(row, 0).map_err(backend)?;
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
        .map_err(backend)?;
    query
        .query_map([session.to_string()], |r| rows::document(r, 0))
        .map_err(backend)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(backend)
}
