//! A node's materialized Sessions beside the control plane, and alignment against it.
use crate::{Control, Root};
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
    /// A Session archived with its root gets the root's halt, and its row is archived.
    Archive(ArchivedWithRoot),
    /// An unarchived root created to run on this node gets its row from its record.
    Materialize(Root),
}

/// One Session archived because its root was archived: the fact its halt and timestamp come from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchivedWithRoot {
    /// The Session: the root, or one of its descendants on this node.
    pub session: SessionId,
    /// The root whose archive the control plane recorded.
    pub root: SessionRef,
    /// The time that archive records.
    pub at: DateTime<Utc>,
}

impl ArchivedWithRoot {
    /// The halt this Session receives, at the time the archive records.
    ///
    /// The root's comes from the control plane and a descendant's from its parent, as a halt
    /// passed down the tree does. Its identity derives from the root and the Session, so the
    /// Inbox takes it once however often a node derives it.
    pub fn halt(&self) -> Event {
        Event {
            id: EventId::archive_halt(self.root.id, self.session),
            session: self.session,
            source: if self.session == self.root.id {
                EventSource::ControlPlane
            } else {
                EventSource::Parent
            },
            // Only the owner archives a root.
            body: EventBody::Halt(Halt {
                root: self.root.clone(),
                by: None,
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

    /// The unarchived children under each parent, in identity order.
    fn unarchived_children(&self) -> BTreeMap<SessionId, Vec<SessionId>> {
        let mut children: BTreeMap<SessionId, Vec<SessionId>> = BTreeMap::new();
        for (session, entry) in &self.sessions {
            if let (Some(parent), false) = (entry.parent, entry.archived) {
                children.entry(parent).or_default().push(*session);
            }
        }
        children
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
/// and no two unarchived rows ever share one. The archives go root by root in identity order:
/// the root first, then its subtree depth first with siblings in identity order. The new rows
/// follow in identity order.
pub fn align(control: &Control, sessions: &NodeSessions) -> Vec<NodeSessionWrite> {
    let mut writes = Vec::new();
    let mut materialized = Vec::new();
    let mut children = None;
    for record in control.roots() {
        let root = &record.root;
        match (sessions.session(root.id()), record.archived_at) {
            (Some(entry), Some(at)) if !entry.archived => {
                let children = children.get_or_insert_with(|| sessions.unarchived_children());
                let reference = root.reference();
                let mut pending = vec![root.id()];
                while let Some(session) = pending.pop() {
                    writes.push(NodeSessionWrite::Archive(ArchivedWithRoot {
                        session,
                        root: reference.clone(),
                        at,
                    }));
                    pending.extend(children.get(&session).into_iter().flatten().rev());
                }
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
