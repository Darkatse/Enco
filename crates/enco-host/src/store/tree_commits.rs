//! The commits to each tree of Sessions, in the order its holder made them: writing one, whoever
//! made it, and reading them back.
//!
//! The holder of a tree numbers its commits, and every copy of the tree takes them by number
//! through the function that wrote them at the holder. So at each commit the Logs and rows of a
//! copy are those the holder had at it. What must hold before a commit is written, and what else
//! goes with it, differ between the two and are each caller's own.
use super::{
    BackendResult, accept, changes::SessionTransaction, encode, log, rows, schedules, sessions,
    signed,
};
use crate::sqlite::{optional_document, optional_text, optional_unsigned, text, timestamp};
use enco_core::*;
use enco_kernel::StoreError;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

/// How far a node's copy of a tree goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct CopyEnd {
    /// The tree, by its root.
    pub(super) root: SessionId,
    /// The last commit to it the node has; none before the first.
    pub(super) last: Option<TreePos>,
}

/// Where the next commit to the tree of `root` stands in `epoch`: after the last one there.
pub(super) fn next_pos(
    connection: &Connection,
    root: SessionId,
    epoch: Epoch,
) -> Result<TreePos, StoreError> {
    let last = connection
        .query_row(
            "SELECT COALESCE(MAX(number),0) FROM tree_commits WHERE root=? AND epoch=?",
            params![root.to_string(), signed(epoch.0)?],
            |row| rows::unsigned(row, 0),
        )
        .backend()?;
    Ok(TreePos {
        epoch,
        number: last + 1,
    })
}

/// Copy `commit`, which the holder of the tree of `root` made, into this node's copy of the tree.
///
/// Fails when it is not the one that follows the copy's last.
pub(super) fn copy(
    tx: &mut SessionTransaction<'_>,
    root: SessionId,
    commit: &TreeCommit,
) -> Result<(), StoreError> {
    let expected = next_pos(tx, root, commit.pos.epoch)?;
    if commit.pos != expected {
        return Err(StoreError::backend(format!(
            "the next commit to the copy of tree {root} is {expected:?}, not {:?}",
            commit.pos
        )));
    }
    match &commit.change {
        TreeChange::Appended { session, entries } => {
            let row = sessions::recorded(tx, *session)?;
            append(tx, root, commit.pos, row, entries)
        }
        TreeChange::ChildArchived(archive) => {
            archive_child(tx, root, commit.pos, archive).map(|_| ())
        }
    }
}

/// Append `entries`, at least one, to a Session's Log, as the commit at `pos` to the tree of
/// `root`.
///
/// `row` is the Session's row as the caller's transaction read it. The Session's rows, and the row
/// of each child the entries create, follow in the same transaction. An input the entries consume
/// leaves this node's Inbox, where it waits when this node accepted it.
pub(super) fn append(
    tx: &mut SessionTransaction<'_>,
    root: SessionId,
    pos: TreePos,
    row: SessionRecord,
    entries: &[Entry],
) -> Result<(), StoreError> {
    let (Some(first), Some(last)) = (entries.first(), entries.last()) else {
        return Err(StoreError::EmptyCommit);
    };
    let session = row.id;
    for entry in entries {
        tx.execute(
            "INSERT INTO log(session_id,epoch,seq,at,body) VALUES (?,?,?,?,?)",
            params![
                session.to_string(),
                signed(entry.pos.epoch.0)?,
                signed(entry.pos.seq.0)?,
                timestamp(entry.at),
                encode(&entry.body)?
            ],
        )
        .backend()?;
    }
    for event in entries.iter().filter_map(|entry| entry.body.consumed()) {
        accept::remove(tx, event.id)?;
    }
    for creation in entries
        .iter()
        .filter_map(|entry| entry.body.created_child())
    {
        sessions::materialize(tx, creation)?;
    }
    // The rows are folds of the Log, so they change in the transaction that appends to the Log.
    sessions::apply(tx, row, entries)?;
    schedules::apply(tx, session, entries)?;
    tx.execute(
        "INSERT INTO tree_commits(root,epoch,number,session_id,first_seq,last_seq)
         VALUES (?,?,?,?,?,?)",
        params![
            root.to_string(),
            signed(pos.epoch.0)?,
            signed(pos.number)?,
            session.to_string(),
            signed(first.pos.seq.0)?,
            signed(last.pos.seq.0)?
        ],
    )
    .backend()?;
    tx.log_changed(session);
    tx.tree_changed(root);
    Ok(())
}

/// Archive the child `archive` names with its unarchived subtree, as the commit at `pos` to the
/// tree of `root`; returns the Sessions it took, the child first.
pub(super) fn archive_child(
    tx: &mut SessionTransaction<'_>,
    root: SessionId,
    pos: TreePos,
    archive: &Archive,
) -> Result<Vec<SessionId>, StoreError> {
    let taken = sessions::node_sessions(tx)?.unarchived_subtree(archive.top.id);
    for session in &taken {
        tx.execute(
            "UPDATE sessions SET archived_with_child_at=? WHERE id=?",
            params![timestamp(archive.at), session.to_string()],
        )
        .backend()?;
    }
    tx.execute(
        "INSERT INTO tree_commits(root,epoch,number,session_id,archived_at,archived_by)
         VALUES (?,?,?,?,?,?)",
        params![
            root.to_string(),
            signed(pos.epoch.0)?,
            signed(pos.number)?,
            archive.top.id.to_string(),
            timestamp(archive.at),
            archive.by.as_ref().map(encode).transpose()?
        ],
    )
    .backend()?;
    tx.tree_changed(root);
    Ok(taken)
}

/// The commit to the tree of `root` that follows `after`, or its first; none when there is none
/// yet.
pub(super) fn next(
    connection: &Connection,
    root: SessionId,
    after: Option<TreePos>,
) -> Result<Option<TreeCommit>, StoreError> {
    let after = after.unwrap_or(TreePos {
        epoch: Epoch(0),
        number: 0,
    });
    let commit = connection
        .query_row(
            "SELECT t.epoch,t.number,t.session_id,s.name,t.first_seq,t.last_seq,
                    t.archived_at,t.archived_by
             FROM tree_commits t JOIN sessions s ON s.id=t.session_id
             WHERE t.root=? AND (t.epoch,t.number)>(?,?)
             ORDER BY t.epoch,t.number LIMIT 1",
            params![
                root.to_string(),
                signed(after.epoch.0)?,
                signed(after.number)?
            ],
            |row| {
                let pos = TreePos {
                    epoch: Epoch(rows::unsigned(row, 0)?),
                    number: rows::unsigned(row, 1)?,
                };
                let session = SessionRef {
                    id: text(row, 2)?,
                    name: text(row, 3)?,
                };
                let entries = (optional_unsigned(row, 4)?, optional_unsigned(row, 5)?);
                let archive = (optional_text(row, 6)?, optional_document(row, 7)?);
                Ok((pos, session, entries, archive))
            },
        )
        .optional()
        .backend()?;
    let Some((pos, session, entries, (archived_at, by))) = commit else {
        return Ok(None);
    };
    let change = match (entries, archived_at) {
        (_, Some(at)) => TreeChange::ChildArchived(Archive {
            top: session,
            by,
            at,
        }),
        ((Some(first), Some(last)), None) => TreeChange::Appended {
            session: session.id,
            entries: log::entries_between(connection, session.id, pos.epoch, first, last)?,
        },
        ((_, _), None) => {
            return Err(StoreError::backend(format!(
                "commit {pos:?} to tree {root} names neither entries nor an archive"
            )));
        }
    };
    Ok(Some(TreeCommit { pos, change }))
}

/// Where this node's unfinished copies of the trees `holder` holds end.
///
/// A copy is finished once every Log of the tree has ended, and no commit to the tree follows
/// then: the Log of a child's parent ends after the entry that creates the child, so no Session is
/// missing.
pub(super) fn unfinished(
    connection: &Connection,
    holder: NodeId,
) -> Result<Vec<CopyEnd>, StoreError> {
    let trees = connection
        .prepare(
            "SELECT s.root,r.node FROM sessions s JOIN root_directory r ON r.id=s.root
             GROUP BY s.root HAVING MIN(s.log_ended)=0 ORDER BY s.root",
        )
        .backend()?
        .query_map([], |row| Ok((text(row, 0)?, rows::binding(row, 1)?)))
        .backend()?
        .collect::<Result<Vec<(SessionId, Binding)>, _>>()
        .backend()?;
    trees
        .into_iter()
        .filter(|(_, binding)| binding.node == holder)
        .map(|(root, _)| {
            let last = last(connection, root)?;
            Ok(CopyEnd { root, last })
        })
        .collect()
}

/// The last commit to the tree of `root` this node has; none before the first.
fn last(connection: &Connection, root: SessionId) -> Result<Option<TreePos>, StoreError> {
    connection
        .query_row(
            "SELECT epoch,number FROM tree_commits
             WHERE root=? ORDER BY epoch DESC,number DESC LIMIT 1",
            [root.to_string()],
            |row| {
                Ok(TreePos {
                    epoch: Epoch(rows::unsigned(row, 0)?),
                    number: rows::unsigned(row, 1)?,
                })
            },
        )
        .optional()
        .backend()
}

/// The time of the last commit to the tree of `root` this node has: that of its last entry, or of
/// its archive; none before the first.
pub(super) fn last_at(
    connection: &Connection,
    root: SessionId,
) -> Result<Option<DateTime<Utc>>, StoreError> {
    connection
        .query_row(
            "SELECT COALESCE(t.archived_at,l.at)
             FROM tree_commits t
             LEFT JOIN log l ON l.session_id=t.session_id AND l.epoch=t.epoch AND l.seq=t.last_seq
             WHERE t.root=? ORDER BY t.epoch DESC,t.number DESC LIMIT 1",
            [root.to_string()],
            |row| text(row, 0),
        )
        .optional()
        .backend()
}

#[cfg(test)]
mod tests;
