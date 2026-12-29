//! What a takeover left out of a tree: finding it at the end of this node's copy, telling the tree
//! of it, and cutting it.
//!
//! The node that takes a tree over goes on from the last commit it has. The node that held the tree
//! may have written more, which is then no part of the tree's line: a fork. That node keeps the
//! fork as content, tells the tree's root of it in an input, and is a copy of the line from then
//! on. A node that had only copied such commits cuts them; the one that made them tells of them.
use super::{
    BackendResult, Database, StoreError,
    accept::{self, encode_events},
    changes::SessionTransaction,
    content::Contents,
    control, encode, log, plans, rows, schedules, sessions, signed,
    tree_commits::after,
};
use crate::{clock::SystemClock, sqlite::Ordered};
use enco_core::*;
use enco_kernel::{Clock, ContentKind, ForkPart, fork_notice};
use rusqlite::{Connection, OptionalExtension, params};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::Arc,
};

/// The end of this node's copy of a tree that a takeover left out of the tree's line.
#[derive(Debug, PartialEq)]
pub(super) struct Fork {
    /// Its commits, at least one, in order.
    commits: Vec<TreeCommit>,
    /// The Sessions it created, each after its parent.
    created: Vec<SessionId>,
    /// The inputs that wait here and point into it: for a Session it created or from one, to go
    /// back to an entry of it, or about a schedule set in it.
    pub(super) unread: Vec<Event>,
}

/// What stands after `kept` in this node's copy of the tree of `root`; none when nothing does.
pub(super) fn find(
    connection: &Connection,
    root: SessionId,
    kept: Option<CommitPos>,
) -> Result<Option<Fork>, StoreError> {
    let mut commits: Vec<TreeCommit> = Vec::new();
    let mut end = kept;
    while let Some(commit) = after(connection, root, end)? {
        end = Some(commit.pos);
        commits.push(commit);
    }
    if commits.is_empty() {
        return Ok(None);
    }
    let facts = commits.iter().flat_map(|commit| commit.change.facts());
    let created = facts.filter_map(EntryBody::created_child);
    let created: Vec<_> = created.map(|creation| creation.id).collect();
    let waiting = accept::waiting_inputs(connection, root, None, None)?.into_iter();
    let unread = waiting.map(|(_, event)| event);
    let unread = unread.filter(|event| points_into(&commits, &created, event));
    Ok(Some(Fork {
        unread: unread.collect(),
        commits,
        created,
    }))
}

/// Whether `event` is for or from one of the Sessions that `commits` `created`, goes back to an
/// entry of theirs, or is about a schedule they set.
fn points_into(commits: &[TreeCommit], created: &[SessionId], event: &Event) -> bool {
    let from = match &event.source {
        EventSource::Child(child) => Some(child.id),
        _ => None,
    };
    let has = |pos: LogPos| {
        let mut appended = commits.iter().filter_map(|commit| match &commit.change {
            TreeChange::Appended { session, entries } if *session == event.session => Some(entries),
            _ => None,
        });
        appended.any(|entries| entries.iter().any(|entry| entry.pos == pos))
    };
    let set_there = |schedule: ScheduleId| {
        let facts = commits.iter().flat_map(|commit| commit.change.facts());
        let mut set = facts.filter_map(EntryBody::created_schedule);
        set.any(|created| created == schedule)
    };
    created.contains(&event.session)
        || from.is_some_and(|child| created.contains(&child))
        || event.body.goes_back_to().is_some_and(has)
        || event.body.schedule().is_some_and(set_there)
}

impl Fork {
    /// Where it starts in the Log of each Session that has entries in it.
    fn starts(&self) -> BTreeMap<SessionId, LogPos> {
        let mut starts = BTreeMap::new();
        for commit in &self.commits {
            if let TreeChange::Appended { session, entries } = &commit.change {
                starts.entry(*session).or_insert(entries[0].pos);
            }
        }
        starts
    }
}

/// What this node did itself in a fork, with what was still to be read there, to tell the root of.
struct OwnWork {
    node: NodeRef,
    parts: Vec<ForkPart>,
    unread: Vec<(SessionName, Event)>,
    /// The plans its entries name.
    plans: BTreeSet<ContentHash>,
    /// All of it as [`ForkItem`]s, one on a line.
    items: String,
    /// The blobs those name.
    named: BTreeSet<ContentHash>,
}

/// The input that tells the root of a tree what `node`, whose database this is, did in `fork`; none
/// when there is nothing to tell, or no one to tell it.
///
/// The record it names is stored when this returns.
pub(super) async fn notice(
    database: &Ordered<Database>,
    contents: &Contents,
    node: NodeId,
    root: SessionId,
    fork: &Arc<Fork>,
) -> Result<Option<Event>, StoreError> {
    let read = {
        let fork = fork.clone();
        move |connection: &_| own_work(connection, node, root, &fork)
    };
    let Some(work) = database.read(read).await? else {
        return Ok(None);
    };
    let mut plans = HashMap::new();
    for plan in work.plans {
        plans.insert(plan, plans::recorded(database, plan).await?);
    }
    let items = work.items.as_bytes();
    let record = ForkRecord {
        items: ContentHash::of(items),
        named: work.named.into_iter().collect(),
    };
    let path = contents.portable_path(&record.items);
    let Some(notice) = fork_notice(&work.parts, &work.unread, &plans, record, &path) else {
        return Ok(None);
    };
    contents.put(ContentKind::Blob, items).await?;
    Ok(Some(Event {
        id: EventId::new(),
        session: root,
        source: EventSource::FormerHolder(work.node),
        body: EventBody::Fork(notice),
        received_at: SystemClock.now(),
    }))
}

/// What `node`, whose database this is, did itself in `fork`; none when it did nothing there, or
/// the root is archived and takes no input.
fn own_work(
    connection: &Connection,
    node: NodeId,
    root: SessionId,
    fork: &Fork,
) -> Result<Option<OwnWork>, StoreError> {
    let record = control::root(connection, root)?.ok_or(StoreError::UnknownSession(root))?;
    if record.archived_at.is_some() {
        return Ok(None);
    }
    let own = |commit: &&TreeCommit| record.holder_in(commit.pos.epoch) == Some(node);
    let commits: Vec<_> = fork.commits.iter().filter(own).collect();
    if commits.is_empty() {
        return Ok(None);
    }
    let mut parts = vec![root];
    let mut entries: BTreeMap<SessionId, Vec<Entry>> = BTreeMap::new();
    let mut archived = BTreeSet::new();
    for commit in &commits {
        let session = match &commit.change {
            TreeChange::Appended {
                session,
                entries: appended,
            } => {
                let of_session = entries.entry(*session).or_default();
                of_session.extend(appended.iter().cloned());
                *session
            }
            TreeChange::ChildArchived(archive) if archive.by.is_none() => {
                archived.insert(archive.top.id);
                archive.top.id
            }
            // The call that asked for it tells of it.
            TreeChange::ChildArchived(_) => continue,
        };
        if !parts.contains(&session) {
            parts.push(session);
        }
    }
    let parts = parts.into_iter().map(|session| {
        let entries = entries.remove(&session).unwrap_or_default();
        let round = match entries.first() {
            Some(first) => round_before(connection, session, first.pos)?,
            None => Vec::new(),
        };
        Ok(ForkPart {
            session: sessions::recorded(connection, session)?.name,
            created: fork.created.contains(&session),
            archived: archived.contains(&session),
            round,
            entries,
        })
    });
    let parts = parts.collect::<Result<Vec<_>, StoreError>>()?;
    let unread = fork.unread.iter().map(|event| {
        let session = sessions::recorded(connection, event.session)?;
        Ok((session.name, event.clone()))
    });
    let facts = commits.iter().flat_map(|commit| commit.change.facts());
    let made = commits
        .iter()
        .map(|commit| ForkItem::Commit((*commit).clone()));
    let waited = fork
        .unread
        .iter()
        .map(|event| ForkItem::Unread(event.clone().into()));
    let (mut items, mut named) = (String::new(), BTreeSet::new());
    for item in made.chain(waited) {
        items.push_str(&encode(&item)?);
        items.push('\n');
        named.extend(item.blobs());
    }
    let rounds = parts.iter().flat_map(|part| &part.round);
    let plans = rounds.map(|entry| &entry.body).chain(facts);
    Ok(Some(OwnWork {
        node: control::members::node_ref(connection, node)?,
        unread: unread.collect::<Result<_, StoreError>>()?,
        plans: plans.filter_map(EntryBody::plan).collect(),
        items,
        named,
        parts,
    }))
}

/// The entries of `session` before the one at `pos`, from the start of the Round it falls in.
fn round_before(
    connection: &Connection,
    session: SessionId,
    pos: LogPos,
) -> Result<Vec<Entry>, StoreError> {
    let start: Option<LogPos> = connection
        .query_row(
            "SELECT epoch,seq FROM log
             WHERE session_id=? AND kind='round_started' AND (epoch,seq)<(?,?)
             ORDER BY epoch DESC,seq DESC LIMIT 1",
            params![
                session.to_string(),
                signed(pos.epoch.0)?,
                signed(pos.seq.0)?
            ],
            |row| {
                Ok(LogPos {
                    epoch: Epoch(rows::unsigned(row, 0)?),
                    seq: Seq(rows::unsigned(row, 1)?),
                })
            },
        )
        .optional()
        .backend()?;
    let Some(start) = start else {
        return Ok(Vec::new());
    };
    let mut entries = log::log(connection, session, Some(start))?;
    entries.retain(|entry| entry.pos < pos);
    Ok(entries)
}

/// Cut `fork`, the end of this node's copy of the tree of `root`, and give the root the `notice` of
/// it, if there is one.
///
/// What is left is as if the fork had never been written: the Sessions it created are gone, and
/// every row is folded anew from the commits that stay. What still waited here for the tree waits
/// on, after the notice, but for what pointed into the fork and what the tree now refuses, such as
/// the halts that an archive in the fork brought.
pub(super) fn cut(
    tx: &mut SessionTransaction<'_>,
    root: SessionId,
    fork: &Fork,
    notice: Option<Event>,
) -> Result<(), StoreError> {
    if notice.is_none() {
        for event in &fork.unread {
            tracing::warn!(session = %event.session, event = %event.id, "an input goes with the fork it points into, and no one is told");
        }
    }
    let mut waiting = accept::take_waiting(tx, root)?;
    waiting.retain(|event| !fork.unread.contains(event));
    let first = fork.commits[0].pos;
    tx.execute(
        "DELETE FROM tree_commits WHERE root=? AND (epoch,number)>=(?,?)",
        params![
            root.to_string(),
            signed(first.epoch.0)?,
            signed(first.number)?
        ],
    )
    .backend()?;
    let starts = fork.starts();
    for (session, start) in &starts {
        tx.execute(
            "DELETE FROM log WHERE session_id=? AND (epoch,seq)>=(?,?)",
            params![
                session.to_string(),
                signed(start.epoch.0)?,
                signed(start.seq.0)?
            ],
        )
        .backend()?;
    }
    // A child before its parent, whose row it names.
    for session in fork.created.iter().rev() {
        schedules::remove(tx, *session)?;
        tx.execute("DELETE FROM sessions WHERE id=?", [session.to_string()])
            .backend()?;
        tx.log_changed(*session);
    }
    let stays = |session: &&SessionId| !fork.created.contains(session);
    for session in starts.keys().filter(stays) {
        let log = log::log(tx, *session, None)?;
        sessions::refold(tx, *session, &log)?;
        schedules::refold(tx, *session, &log)?;
        tx.log_changed(*session);
    }
    sessions::refold_archives(tx, root)?;
    let inputs: Vec<_> = notice.into_iter().chain(waiting).collect();
    accept::events_in(tx, &encode_events(&inputs)?, None)?;
    tx.tree_changed(root);
    Ok(())
}
