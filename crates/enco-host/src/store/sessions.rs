//! Session rows, each the fold of its creation record, the archive of a child that took it and its
//! own Log.
//!
//! What the control plane says of a tree is read with the row, never kept in it: the Binding of
//! its root, and the archive of its root, which is every Session's that no child's archive took.
//! The Round reads the committed view; every other reader reads the effective one, with the
//! pending commands applied, and the registration's admission every view in between.
use super::{BackendResult, changes::SessionTransaction, control, rows, signed, tree_commits};
use crate::sqlite::timestamp;
use enco_core::*;
use enco_kernel::StoreError;
use enco_space::{NodeSession, NodeSessions};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use std::collections::{BTreeMap, BTreeSet};

const COLUMNS: &str = "s.id,s.name,s.root,s.created_at,s.created_in,b.node,b.epoch,
    COALESCE(s.archived_with_child_at,a.at),s.log_ended,s.profile,s.working_dir_node,
    s.working_dir_path,p.id,p.name";
/// Every Session's row `s`, with the Binding `b` of its tree, the archive `a` of its root, and its
/// parent `p`.
pub(super) const FROM: &str = "sessions s JOIN tree_bindings b ON b.root = s.root
    LEFT JOIN root_archives a ON a.root = s.root
    LEFT JOIN sessions p ON p.id = s.parent";
/// Holds of a row of [`FROM`] that neither a child's archive nor its root's took.
pub(super) const UNARCHIVED: &str = "s.archived_with_child_at IS NULL AND a.at IS NULL";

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
    profiles_of(connection, unarchived(connection)?)
}

/// The profiles in use in the tree of `root`, as [`profiles_in_use`] finds them, each with the
/// first Session that names it: the root when it does.
pub(super) fn profiles_in_tree(
    connection: &Connection,
    root: SessionId,
) -> Result<BTreeMap<ProfileName, SessionName>, StoreError> {
    let mut sessions = unarchived(connection)?;
    sessions.retain(|session| session.root == root);
    let named = profiles_of(connection, sessions)?.into_iter();
    Ok(named
        .filter_map(|(profile, sessions)| Some((profile, sessions.into_iter().next()?)))
        .collect())
}

/// The profiles that `sessions` name in their committed view and after each pending Event, each
/// with those Sessions in the order given.
fn profiles_of(
    connection: &Connection,
    sessions: Vec<SessionRecord>,
) -> Result<BTreeMap<ProfileName, Vec<SessionName>>, StoreError> {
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

/// The committed view of every unarchived Session, in the order this node got their rows.
fn unarchived(connection: &Connection) -> Result<Vec<SessionRecord>, StoreError> {
    select(
        connection,
        &format!("SELECT {COLUMNS} FROM {FROM} WHERE {UNARCHIVED} ORDER BY s.rowid"),
        [],
    )
}

/// The committed view of every Session, in the order this node got their rows.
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
        &format!("SELECT {COLUMNS} FROM {FROM} WHERE s.parent=? AND {UNARCHIVED} ORDER BY s.rowid"),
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
            &format!("SELECT {COLUMNS} FROM {FROM} WHERE s.name=? AND {UNARCHIVED}"),
            [name],
            rows::session,
        )
        .optional()
        .backend()?
        .map(|row| effective(connection, row))
        .transpose()
}

/// The archived Sessions that had this name, in the order this node got their rows.
pub(super) fn archived_named(
    connection: &Connection,
    name: &str,
) -> Result<Vec<SessionId>, StoreError> {
    connection
        .prepare(&format!(
            "SELECT s.id FROM {FROM} WHERE s.name=? AND NOT ({UNARCHIVED}) ORDER BY s.rowid"
        ))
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

/// Write the row `creation` starts, with an empty Log, in the tree of its parent, or in its own
/// when it creates a root.
///
/// A child's record is appended to its parent's Log in the same transaction. The parent's actor
/// alone names its children, in call order, and stops at the halt of an archive, so the name is
/// free in the tree; the unique index holds it.
pub(super) fn materialize(tx: &Transaction<'_>, creation: &Creation) -> Result<(), StoreError> {
    let parent = creation.parent.as_ref().map(|parent| parent.id);
    let root = match parent {
        Some(parent) => recorded(tx, parent)?.root,
        None => creation.id,
    };
    tx.execute(
        "INSERT INTO sessions(id,root,name,created_at,created_in,profile,working_dir_node,working_dir_path,parent,log_ended)
         VALUES (?,?,?,?,?,?,?,?,?,0)",
        params![
            creation.id.to_string(),
            root.to_string(),
            creation.name.as_str(),
            timestamp(creation.created_at),
            signed(creation.binding.epoch.0)?,
            creation.profile.as_str(),
            creation.working_dir.node.to_string(),
            creation.working_dir.path_str(),
            parent.map(|parent| parent.to_string()),
        ],
    )
    .backend()?;
    Ok(())
}

/// The root of the tree that `session` is in, itself for a root; none when this node has no such
/// Session, or no more.
pub(super) fn root_of(
    connection: &Connection,
    session: SessionId,
) -> Result<Option<SessionId>, StoreError> {
    connection
        .query_row(
            "SELECT root FROM sessions WHERE id=?",
            [session.to_string()],
            |row| rows::text(row, 0),
        )
        .optional()
        .backend()
}

/// Fold the entries a Session's commit appends into `before`, its row as the commit found it.
pub(super) fn apply(
    tx: &Transaction<'_>,
    before: SessionRecord,
    entries: &[Entry],
) -> Result<(), StoreError> {
    let mut row = before.clone();
    for entry in entries {
        row.apply(&entry.body);
    }
    if row != before {
        update(tx, &row)?;
    }
    Ok(())
}

/// Write what the Log of a Session made of its row.
fn update(tx: &Transaction<'_>, row: &SessionRecord) -> Result<(), StoreError> {
    tx.execute(
        "UPDATE sessions SET profile=?,working_dir_node=?,working_dir_path=?,log_ended=?
         WHERE id=?",
        params![
            row.profile.as_str(),
            row.working_dir.node.to_string(),
            row.working_dir.path_str(),
            row.log_ended,
            row.id.to_string()
        ],
    )
    .backend()?;
    Ok(())
}

/// Fold the row of `session` anew from its creation record and `log`, the whole of its Log as it is
/// now.
pub(super) fn refold(
    tx: &Transaction<'_>,
    session: SessionId,
    log: &[Entry],
) -> Result<(), StoreError> {
    let row = recorded(tx, session)?;
    let creation = creation(tx, &row)?;
    let log = log.iter().map(|entry| &entry.body);
    let row = SessionRecord::fold(&creation, row.root, row.binding, row.archived_at, log);
    update(tx, &row)
}

/// The record that created the Session `row`, from the root directory or its parent's Log.
fn creation(connection: &Connection, row: &SessionRecord) -> Result<Creation, StoreError> {
    let created = match &row.parent {
        None => control::root(connection, row.id)?.map(|record| record.root.creation().clone()),
        Some(parent) => connection
            .query_row(
                "SELECT json_extract(body,'$.action.delegated.target') FROM log
                 WHERE session_id=? AND kind='tool_call_settled'
                   AND json_extract(body,'$.action.delegated.target.kind')='created'
                   AND json_extract(body,'$.action.delegated.target.id')=?",
                [parent.id.to_string(), row.id.to_string()],
                |created| rows::document(created, 0),
            )
            .optional()
            .backend()?,
    };
    created.ok_or_else(|| {
        StoreError::backend(format!(
            "no record tells how session {} was created",
            row.id
        ))
    })
}

/// Write anew when the archive of a child took each Session of the tree of `root`, by the archives
/// recorded now.
pub(super) fn refold_archives(tx: &Transaction<'_>, root: SessionId) -> Result<(), StoreError> {
    for (session, archive) in node_sessions(tx)?.archived_with_child(root) {
        tx.execute(
            "UPDATE sessions SET archived_with_child_at=? WHERE id=?",
            params![
                archive.map(|archive| timestamp(archive.at)),
                session.to_string()
            ],
        )
        .backend()?;
    }
    Ok(())
}

/// Alignment's view of every Session materialized on this node.
pub(super) fn node_sessions(connection: &Connection) -> Result<NodeSessions, StoreError> {
    let mut waiting: BTreeMap<SessionId, Vec<Event>> = BTreeMap::new();
    let halts = connection
        .prepare(
            "SELECT event FROM inbox WHERE json_extract(event,'$.body.kind')='halt'
             ORDER BY order_no",
        )
        .backend()?
        .query_map([], |row| rows::document::<Event>(row, 0))
        .backend()?
        .collect::<Result<Vec<_>, _>>()
        .backend()?;
    for halt in halts {
        waiting.entry(halt.session).or_default().push(halt);
    }
    let sessions: BTreeMap<SessionId, NodeSession> = connection
        .prepare("SELECT id,root,parent,log_ended FROM sessions")
        .backend()?
        .query_map([], |row| {
            let session = rows::text(row, 0)?;
            let entry = NodeSession {
                root: rows::text(row, 1)?,
                parent: crate::sqlite::optional_text(row, 2)?,
                archived_with_child: None,
                log_ended: row.get(3)?,
                waiting_halts: waiting.remove(&session).unwrap_or_default(),
            };
            Ok((session, entry))
        })
        .backend()?
        .collect::<Result<_, _>>()
        .backend()?;
    let archives = tree_commits::child_archives(connection)?;
    let parent = |session: &SessionId| sessions.get(session)?.parent;
    let sessions = sessions.iter().map(|(session, entry)| {
        // An archive takes every Session under the child that none took before: the nearest counts.
        let mut lineage = std::iter::successors(Some(*session), parent);
        let archive = lineage.find_map(|session| archives.get(&session));
        let entry = NodeSession {
            archived_with_child: archive.cloned(),
            ..entry.clone()
        };
        (*session, entry)
    });
    Ok(sessions.collect())
}

/// Whether a Session that must exist is archived.
pub(super) fn is_archived(connection: &Connection, session: SessionId) -> Result<bool, StoreError> {
    connection
        .query_row(
            &format!("SELECT NOT ({UNARCHIVED}) FROM {FROM} WHERE s.id=?"),
            [session.to_string()],
            |row| row.get(0),
        )
        .optional()
        .backend()?
        .ok_or(StoreError::UnknownSession(session))
}

/// Whether the node whose store `tx` writes to holds a Session that must exist.
pub(super) fn holds(tx: &SessionTransaction<'_>, session: SessionId) -> Result<bool, StoreError> {
    Ok(recorded(tx, session)?.binding.node == tx.node())
}

/// The committed row of a Session that must exist.
pub(super) fn recorded(
    connection: &Connection,
    session: SessionId,
) -> Result<SessionRecord, StoreError> {
    committed(connection, session)?.ok_or(StoreError::UnknownSession(session))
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
