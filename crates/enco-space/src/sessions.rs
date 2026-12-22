//! A node's materialized Sessions beside the control plane, and alignment against it.
use crate::{Control, Root, RootRecord};
use enco_core::{
    DateTime, Event, EventBody, EventId, EventSource, Halt, NodeId, SessionId, SessionRef, Utc,
};
use std::collections::BTreeMap;

/// The Sessions materialized on one node: which exist, under which parent, and whether archived.
///
/// Each entry reflects one row of the node's `sessions` table, where a parent is another entry
/// on the same node and a root has none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeSessions {
    node: NodeId,
    sessions: BTreeMap<SessionId, NodeSession>,
}

/// Alignment's view of one Session materialized on a node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NodeSession {
    /// The parent Session; absent for a root.
    pub parent: Option<SessionId>,
    /// Whether this Session is archived.
    pub archived: bool,
}

/// One change alignment makes to a node's materialized Sessions; the node writes it as it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeSessionWrite {
    /// The control plane archived a root: each Session the archive takes on this node gets the
    /// halt it brings, and its row is archived.
    Archive {
        /// The archive as the control plane recorded it.
        archive: Archive,
        /// The Sessions it takes, the root first.
        sessions: Vec<SessionId>,
    },
    /// An unarchived root created to run on this node gets its row from its record.
    Materialize(Root),
}

/// An archive as it was recorded: every halt it brings follows from it.
///
/// It is recorded where the archived Session's name was given out: a root's by the control plane,
/// a child's by the node that holds its parent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Archive {
    /// The archived Session, which takes its unarchived subtree with it.
    pub top: SessionRef,
    /// The Session that asked for it; absent when the owner did, who alone archives a root.
    pub by: Option<SessionRef>,
    /// The time it records.
    pub at: DateTime<Utc>,
}

impl Archive {
    /// The halt it brings to `session`, which is `top` or lies under it.
    ///
    /// The halt comes from whoever recorded the archive, not from whoever asked for it: a root's
    /// from the control plane, a child's from its parent. Under `top` it comes from the parent,
    /// as a halt passed down the tree does. Its identity derives from `top` and the Session, so
    /// the Inbox takes it once however often a node derives it.
    pub fn halt(&self, session: SessionId) -> Event {
        Event {
            id: EventId::archive_halt(self.top.id, session),
            session,
            source: if session == self.top.id && self.top.name.is_root() {
                EventSource::ControlPlane
            } else {
                EventSource::Parent
            },
            body: EventBody::Halt(Halt {
                root: self.top.clone(),
                by: self.by.clone(),
            }),
            received_at: self.at,
        }
    }
}

impl NodeSessions {
    /// The Sessions materialized on `node`, each keyed by its identity.
    pub fn new(node: NodeId, sessions: impl IntoIterator<Item = (SessionId, NodeSession)>) -> Self {
        Self {
            node,
            sessions: sessions.into_iter().collect(),
        }
    }

    /// Whether `root` was created to run on this node, which is where it gets materialized.
    pub(crate) fn created_here(&self, root: &Root) -> bool {
        root.creation().node == self.node
    }

    pub(crate) fn session(&self, session: SessionId) -> Option<&NodeSession> {
        self.sessions.get(&session)
    }

    pub(crate) fn sessions(&self) -> impl Iterator<Item = (SessionId, &NodeSession)> {
        self.sessions
            .iter()
            .map(|(session, entry)| (*session, entry))
    }

    /// `top` and every Session under it on this node, `top` first, depth first with siblings in
    /// identity order; none when the node has no such Session.
    pub fn subtree(&self, top: SessionId) -> Vec<SessionId> {
        let mut children: BTreeMap<SessionId, Vec<SessionId>> = BTreeMap::new();
        for (session, entry) in &self.sessions {
            if let Some(parent) = entry.parent {
                children.entry(parent).or_default().push(*session);
            }
        }
        let mut subtree = Vec::new();
        let mut pending = Vec::new();
        if self.sessions.contains_key(&top) {
            pending.push(top);
        }
        while let Some(session) = pending.pop() {
            subtree.push(session);
            pending.extend(children.get(&session).into_iter().flatten().rev());
        }
        subtree
    }

    /// The Sessions of [`NodeSessions::subtree`] that are not archived, which are those a halt or
    /// an archive of `top` takes; none when `top` is archived.
    pub fn unarchived_subtree(&self, top: SessionId) -> Vec<SessionId> {
        let mut subtree = self.subtree(top);
        subtree.retain(|session| !self.sessions[session].archived);
        subtree
    }
}

/// The changes that make `sessions` follow `control`; none when they already do.
///
/// It compares the two states and never asks which command changed them, so a node reaches the
/// same rows whether it applied the commands one by one, in batches, or installed a snapshot.
/// A root the control plane archived takes its unarchived subtree here with it. An unarchived
/// root created to run on this node gets a row; one archived before it had a row gets none, for
/// it never runs.
///
/// Every archive comes before any new row, so a name is released before another root takes it
/// and no two unarchived rows ever share one. Archives and new rows each go in the identity order
/// of their roots.
pub fn align(control: &Control, sessions: &NodeSessions) -> Vec<NodeSessionWrite> {
    let mut writes = Vec::new();
    let mut materialized = Vec::new();
    for RootRecord { root, archived_at } in control.roots() {
        match (sessions.session(root.id()), archived_at) {
            (Some(entry), Some(at)) if !entry.archived => {
                writes.push(NodeSessionWrite::Archive {
                    archive: Archive {
                        top: root.reference(),
                        by: None,
                        at: *at,
                    },
                    sessions: sessions.unarchived_subtree(root.id()),
                });
            }
            (None, None) if sessions.created_here(root) => {
                materialized.push(NodeSessionWrite::Materialize(root.clone()));
            }
            // The row already follows, or the root needs none here.
            (Some(_) | None, _) => {}
        }
    }
    writes.extend(materialized);
    writes
}
