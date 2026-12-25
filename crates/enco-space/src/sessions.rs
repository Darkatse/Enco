//! A node's materialized Sessions beside the control plane, and alignment against it.
use crate::{Control, Root, RootRecord};
use enco_core::{Archive, Event, NodeId, SessionId};
use std::collections::BTreeMap;

/// The Sessions materialized on one node: which exist, in which tree and under which parent, and
/// how far each has come in its archive.
///
/// Each entry reflects one row of the node's `sessions` table, where a parent is another entry
/// on the same node and a root has none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeSessions(BTreeMap<SessionId, NodeSession>);

/// Alignment's view of one Session materialized on a node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NodeSession {
    /// The root of the tree this Session is in, itself for a root.
    pub root: SessionId,
    /// The parent Session; absent for a root.
    pub parent: Option<SessionId>,
    /// Whether the archive of a child took this Session, itself or one it is under. That a root is
    /// archived, and its tree with it, only the control plane says.
    pub archived_with_child: bool,
    /// Whether this Session was given the halt its archive brings, taken or not.
    pub has_archive_halt: bool,
}

/// What alignment changes in a node's materialized Sessions; the node writes it as it is.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NodeSessionWrites {
    /// The unarchived roots that get their rows from their records.
    pub roots: Vec<Root>,
    /// The halts that the archives of roots bring, each for one Session.
    pub halts: Vec<Event>,
}

impl FromIterator<(SessionId, NodeSession)> for NodeSessions {
    /// The Sessions materialized on a node, each keyed by its identity.
    fn from_iter<I: IntoIterator<Item = (SessionId, NodeSession)>>(sessions: I) -> Self {
        Self(sessions.into_iter().collect())
    }
}

impl NodeSessions {
    pub(crate) fn session(&self, session: SessionId) -> Option<&NodeSession> {
        self.0.get(&session)
    }

    pub(crate) fn sessions(&self) -> impl Iterator<Item = (SessionId, &NodeSession)> {
        self.0.iter().map(|(session, entry)| (*session, entry))
    }

    /// `top` and every Session under it on this node, `top` first, depth first with siblings in
    /// identity order; none when the node has no such Session.
    pub fn subtree(&self, top: SessionId) -> Vec<SessionId> {
        let mut children: BTreeMap<SessionId, Vec<SessionId>> = BTreeMap::new();
        for (session, entry) in &self.0 {
            if let Some(parent) = entry.parent {
                children.entry(parent).or_default().push(*session);
            }
        }
        let mut subtree = Vec::new();
        let mut pending = Vec::new();
        if self.0.contains_key(&top) {
            pending.push(top);
        }
        while let Some(session) = pending.pop() {
            subtree.push(session);
            pending.extend(children.get(&session).into_iter().flatten().rev());
        }
        subtree
    }

    /// The Sessions of [`NodeSessions::subtree`] that no child's archive took; none when one took
    /// `top`.
    ///
    /// They are those a halt or an archive of `top` takes.
    pub fn unarchived_subtree(&self, top: SessionId) -> Vec<SessionId> {
        let mut subtree = self.subtree(top);
        subtree.retain(|session| !self.0[session].archived_with_child);
        subtree
    }
}

/// The changes that make `sessions`, those of `node`, follow `control`; none when they already do.
///
/// It compares the two states and never asks which command changed them, so a node that applies
/// commands in batches or installs a snapshot misses nothing they leave.
///
/// A node has a row for every unarchived root once it is a member, and none before. One that joins
/// applies the log from its start: if it took rows on the way, how the log came in batches would
/// decide which archived roots it has. A root archived before it had a row gets none, for it never
/// runs again; so does one whose creation and archive come in one batch.
///
/// The archive of a root changes no row: the control plane says it for the whole tree. The node
/// that holds the tree gives each Session in it the halt the archive brings, except those an
/// earlier archive of a child took.
pub fn align(control: &Control, node: NodeId, sessions: &NodeSessions) -> NodeSessionWrites {
    if control.member_record(node).is_none() {
        return NodeSessionWrites::default();
    }
    let roots = control
        .roots()
        .filter(|record| record.archived_at.is_none())
        .filter(|record| sessions.session(record.root.id()).is_none())
        .map(|record| record.root.clone())
        .collect();
    let halts = sessions
        .sessions()
        .filter(|(_, entry)| !entry.archived_with_child && !entry.has_archive_halt)
        .filter_map(|(session, entry)| {
            let RootRecord { root, archived_at } = control.root(entry.root)?;
            let archive = Archive {
                top: root.reference(),
                by: None,
                at: (*archived_at)?,
            };
            root.held_by(node).then(|| archive.halt(session))
        })
        .collect();
    NodeSessionWrites { roots, halts }
}
