//! The commits to each tree of Sessions, in the order its holder made them: writing one, whoever
//! made it, and reading them back.
//!
//! The holder of a tree numbers its commits, on through every hold, and every copy of the tree
//! takes them in order through the function that wrote them at the holder. So at each commit the
//! Logs and rows of a copy are those the holder had at it. What must hold before a commit is
//! written, and what else goes with it, differ between the two and are each caller's own.
//!
//! On one node the commits to a tree are one line, so which commit is right before another is not
//! recorded: a node that tells of a commit reads that from the line, and says it.
use super::{
    BackendResult, accept, changes::SessionTransaction, encode, log, own_lease::OwnLease, rows,
    schedules, sessions, signed,
};
use crate::sqlite::{optional_document, optional_text, optional_unsigned, text, timestamp};
use enco_core::*;
use enco_kernel::StoreError;
use enco_space::{FollowStep, Told, follow};
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// How far a node's copy of a tree goes, as the node asks for what follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct CopyEnd {
    /// The tree, by its root.
    pub(super) root: SessionId,
    /// The hold the tree is in as far as the node knows, which is told of no commit of a later one.
    ///
    /// It may be the holder of one in between, and would then go on after that commit.
    pub(super) hold: Epoch,
    /// The last commit to it the node has; none before the first.
    pub(super) last: Option<TreePos>,
}

/// The copy of a tree on which a node accepted inputs, as it hands them over.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct AcceptedOn {
    /// The tree, by its root.
    pub(super) root: SessionId,
    /// The last commit to it the copy had; none before the first.
    pub(super) last: Option<TreePos>,
}

/// A commit to a tree as one node tells another of it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct ToldCommit {
    /// The commit right before it where it was read; none for the tree's first.
    pub(super) previous: Option<TreePos>,
    pub(super) commit: TreeCommit,
}

/// Where the next commit to the tree of the Session `row` stands, which this node makes as its
/// holder in the hold `held`.
///
/// Whatever a holder writes to a tree takes its place here. Fails with `Fenced` when this node does
/// not hold the tree, or not in that hold, and with `OutOfContact` when by its `lease` it is out of
/// contact for too long to go on with what it holds.
pub(super) fn next_as_holder(
    tx: &SessionTransaction<'_>,
    row: &SessionRecord,
    held: Epoch,
    lease: &OwnLease,
) -> Result<TreePos, StoreError> {
    let binding = row.binding;
    if binding.node != tx.node() || binding.epoch != held {
        return Err(StoreError::Fenced {
            session: row.id,
            binding,
            epoch: held,
        });
    }
    if !lease.goes_on(tx, tx.node())? {
        return Err(StoreError::OutOfContact);
    }
    Ok(next_pos(last(tx, row.root)?, held))
}

/// Where the commit that follows the one at `last` stands, when it is made in the hold `epoch`.
fn next_pos(last: Option<TreePos>, epoch: Epoch) -> TreePos {
    TreePos {
        epoch,
        number: last.map_or(1, |last| last.number + 1),
    }
}

/// What this node does as it is `told` of a commit to the tree of `root`.
pub(super) fn step(
    connection: &Connection,
    node: NodeId,
    root: SessionId,
    told: &ToldCommit,
) -> Result<FollowStep, StoreError> {
    let binding = sessions::recorded(connection, root)?.binding;
    let last = last(connection, root)?;
    let shared = match told.previous {
        Some(previous) => last_through(connection, root, previous)?,
        None => None,
    };
    let told = Told {
        pos: told.commit.pos,
        previous: told.previous,
    };
    Ok(follow(node, binding, last, shared, told))
}

/// Write `commit`, which a holder of the tree of `root` made, as the next in this node's copy.
pub(super) fn copy(
    tx: &mut SessionTransaction<'_>,
    root: SessionId,
    commit: &TreeCommit,
) -> Result<(), StoreError> {
    match &commit.change {
        TreeChange::Appended { session, entries } => {
            let row = sessions::recorded(tx, *session)?;
            append(tx, commit.pos, row, entries)
        }
        TreeChange::ChildArchived(archive) => {
            archive_child(tx, root, commit.pos, archive).map(|_| ())
        }
    }
}

/// Append `entries`, at least one, to a Session's Log, as the commit at `pos` to its tree.
///
/// `row` is the Session's row as the caller's transaction read it. The Session's rows, and the row
/// of each child the entries create, follow in the same transaction. An input the entries consume
/// leaves this node's Inbox, where it waits when this node accepted it.
pub(super) fn append(
    tx: &mut SessionTransaction<'_>,
    pos: TreePos,
    row: SessionRecord,
    entries: &[Entry],
) -> Result<(), StoreError> {
    let (Some(first), Some(last)) = (entries.first(), entries.last()) else {
        return Err(StoreError::EmptyCommit);
    };
    let (session, root) = (row.id, row.root);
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

/// What comes next for `copy` of what this node has of its tree; none when nothing does yet.
pub(super) fn next(
    connection: &Connection,
    CopyEnd { root, hold, last }: CopyEnd,
) -> Result<Option<ToldCommit>, StoreError> {
    let Some(commit) = after(connection, root, last)? else {
        return Ok(None);
    };
    if commit.pos.epoch > hold {
        return Ok(None);
    }
    // The numbers have no gap.
    let before = TreePos {
        number: commit.pos.number - 1,
        ..commit.pos
    };
    let previous = last_through(connection, root, before)?;
    Ok(Some(ToldCommit { previous, commit }))
}

/// The first commit to the tree of `root` after `after`, or its first; none when there is none.
pub(super) fn after(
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
            "SELECT s.root,b.node,b.epoch FROM sessions s JOIN tree_bindings b ON b.root=s.root
             GROUP BY s.root HAVING MIN(s.log_ended)=0 ORDER BY s.root",
        )
        .backend()?
        .query_map([], |row| Ok((text(row, 0)?, rows::binding(row, 1, 2)?)))
        .backend()?
        .collect::<Result<Vec<(SessionId, Binding)>, _>>()
        .backend()?;
    trees
        .into_iter()
        .filter(|(_, binding)| binding.node == holder)
        .map(|(root, binding)| {
            let last = last(connection, root)?;
            let hold = binding.epoch;
            Ok(CopyEnd { root, hold, last })
        })
        .collect()
}

/// The archives of children recorded here, each by the child it archived.
pub(super) fn child_archives(
    connection: &Connection,
) -> Result<BTreeMap<SessionId, Archive>, StoreError> {
    connection
        .prepare(
            "SELECT t.session_id,s.name,t.archived_by,t.archived_at
             FROM tree_commits t JOIN sessions s ON s.id=t.session_id
             WHERE t.archived_at IS NOT NULL",
        )
        .backend()?
        .query_map([], |row| {
            let top = SessionRef {
                id: text(row, 0)?,
                name: text(row, 1)?,
            };
            let archive = Archive {
                top: top.clone(),
                by: optional_document(row, 2)?,
                at: text(row, 3)?,
            };
            Ok((top.id, archive))
        })
        .backend()?
        .collect::<Result<_, _>>()
        .backend()
}

/// The last commit to the tree of `root` this node has; none before the first.
pub(super) fn last(
    connection: &Connection,
    root: SessionId,
) -> Result<Option<TreePos>, StoreError> {
    connection
        .query_row(
            "SELECT epoch,number FROM tree_commits
             WHERE root=? ORDER BY epoch DESC,number DESC LIMIT 1",
            [root.to_string()],
            position,
        )
        .optional()
        .backend()
}

/// Whether this node has all that the copy `on` has of its tree.
///
/// When this node holds the tree, a copy with something it does not have ends in what a takeover
/// left out of the tree.
pub(super) fn covers(connection: &Connection, on: AcceptedOn) -> Result<bool, StoreError> {
    // Two nodes that have a commit at the same position have the same before it.
    Ok(match on.last {
        Some(last) => last_through(connection, on.root, last)? == Some(last),
        None => true,
    })
}

/// The last commit to the tree of `root` this node has that does not stand after `end`.
fn last_through(
    connection: &Connection,
    root: SessionId,
    end: TreePos,
) -> Result<Option<TreePos>, StoreError> {
    connection
        .query_row(
            "SELECT epoch,number FROM tree_commits
             WHERE root=? AND (epoch,number)<=(?,?) ORDER BY epoch DESC,number DESC LIMIT 1",
            params![root.to_string(), signed(end.epoch.0)?, signed(end.number)?],
            position,
        )
        .optional()
        .backend()
}

/// Where a commit stands, from the columns that hold its hold and its number.
fn position(row: &Row<'_>) -> rusqlite::Result<TreePos> {
    Ok(TreePos {
        epoch: Epoch(rows::unsigned(row, 0)?),
        number: rows::unsigned(row, 1)?,
    })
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
