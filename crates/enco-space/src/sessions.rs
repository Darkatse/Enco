//! A node's materialized Sessions beside the control plane, and alignment against it.
use crate::{Control, Root};
use enco_core::{Archive, Event, NodeId, SessionId};
use std::collections::BTreeMap;

/// The Sessions materialized on one node: which exist, in which tree and under which parent, and
/// how far each has come in its archive.
///
/// Each entry reflects one row of the node's `sessions` table, where a parent is another entry
/// on the same node and a root has none.
#[derive(Debug, Clone, PartialEq)]
pub struct NodeSessions(BTreeMap<SessionId, NodeSession>);

/// Alignment's view of one Session materialized on a node.
#[derive(Debug, Clone, PartialEq)]
pub struct NodeSession {
    /// The root of the tree this Session is in, itself for a root.
    pub root: SessionId,
    /// The parent Session; absent for a root.
    pub parent: Option<SessionId>,
    /// The archive of a child that took this Session, itself or one it is under. That a root is
    /// archived, and its tree with it, only the control plane says.
    pub archived_with_child: Option<Archive>,
    /// Whether its Log has ended: it took the halt its archive brings, and takes no input after it.
    pub log_ended: bool,
    /// The halts that wait for it in the node's Inbox.
    pub waiting_halts: Vec<Event>,
}

/// What alignment changes in a node's materialized Sessions; the node writes it as it is.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NodeSessionWrites {
    /// The unarchived roots that get their rows from their records.
    pub roots: Vec<Root>,
    /// The halts that Sessions this node holds are to have, each for one Session: those that
    /// archives bring, and those passed down from above.
    ///
    /// One the Session has already is among them; its Inbox takes it once.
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
        subtree.retain(|session| self.0[session].archived_with_child.is_none());
        subtree
    }

    /// Every Session of the tree of `root`, with the archive of a child that took it, if one did.
    pub fn archived_with_child(
        &self,
        root: SessionId,
    ) -> impl Iterator<Item = (SessionId, Option<&Archive>)> {
        let tree = self.sessions().filter(move |(_, entry)| entry.root == root);
        tree.map(|(session, entry)| (session, entry.archived_with_child.as_ref()))
    }

    /// The halts that `halt`, which halts a subtree, brings the unarchived Sessions under the one
    /// it was given to, each its own.
    pub fn passed_down(&self, halt: &Event) -> Vec<Event> {
        let subtree = self.unarchived_subtree(halt.session).into_iter();
        let below = subtree.filter(|below| *below != halt.session);
        below.map(|below| halt.passed_down(below)).collect()
    }
}

/// The changes that make `sessions`, those of `node`, follow `control`; none when they already do.
///
/// It compares the two states and never asks which command changed them, so a node that applies
/// commands in batches or installs a snapshot misses nothing they leave.
///
/// A full node has a row for every unarchived root once it is a member, and none before; a witness
/// never has any. One that joins applies the log from its start: if it took rows on the way, how
/// the log came in batches would decide which archived roots it has. A root archived before it had
/// a row gets none, for it never runs again; so does one whose creation and archive come in one
/// batch.
///
/// The archive of a root changes no row: the control plane says it for the whole tree.
///
/// Of a tree the node holds, every Session that is to stop gets its own halt: one that is archived,
/// with its root or with a child, and one under a Session for which a halt waits. The node may have
/// come to hold the tree only now, so who has its halt already is not asked.
pub fn align(control: &Control, node: NodeId, sessions: &NodeSessions) -> NodeSessionWrites {
    if !keeps_trees(control, node) {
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
        .filter_map(|(session, entry)| {
            let tree = control.root(entry.root)?;
            tree.held_by(node).then_some((session, entry, tree))
        })
        .flat_map(|(session, entry, tree)| {
            let archive = entry.archived_with_child.clone().or_else(|| tree.archive());
            match archive {
                Some(_) if entry.log_ended => Vec::new(),
                Some(archive) => vec![archive.halt(session)],
                None => {
                    let waiting = entry.waiting_halts.iter();
                    let passed_down = waiting.filter(|halt| halt.halts_subtree());
                    let given = passed_down.flat_map(|halt| sessions.passed_down(halt));
                    given.collect()
                }
            }
        })
        .collect();
    NodeSessionWrites { roots, halts }
}

/// Whether `node` has rows for the trees of the Space: from when it is a full node of it on, also
/// once it was removed.
pub(crate) fn keeps_trees(control: &Control, node: NodeId) -> bool {
    let record = control.member_record(node);
    record.is_some_and(|record| record.member.as_full().is_some())
}
