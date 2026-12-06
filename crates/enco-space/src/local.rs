//! A node's Session rows beside the control plane, and the function that makes them follow it.
use crate::{Control, Root};
use enco_core::{
    DateTime, Event, EventBody, EventId, EventSource, Halt, NodeId, SessionId, SessionRef, Utc,
};
use std::collections::BTreeMap;

/// The skeleton of one node's Session rows: which exist, under which parent, and which are
/// archived.
///
/// The rows are those of one node's table of Sessions, where a parent is a row of the same
/// table and a root's row has none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Local {
    node: NodeId,
    rows: BTreeMap<SessionId, Row>,
}

/// What alignment reads of one Session's row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Row {
    /// The parent's row; absent for a root.
    pub parent: Option<SessionId>,
    /// Whether the row is archived.
    pub archived: bool,
}

/// One change alignment makes to a node's own rows; the node writes it as it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocalWrite {
    /// A Session archived with its root gets the root's halt, and its row is archived.
    Archive(ArchivedWithRoot),
    /// An unarchived root created to run on this node gets its row from its record.
    Materialize(Root),
}

/// One Session that a root's archive takes: the fact its halt and its row's archive time
/// derive from.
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

impl Local {
    /// The rows of the node `node`, each by its Session's identity.
    pub fn new(node: NodeId, rows: impl IntoIterator<Item = (SessionId, Row)>) -> Self {
        Self {
            node,
            rows: rows.into_iter().collect(),
        }
    }

    /// Whether `root` was created to run on this node, which is where it gets its row.
    pub(crate) fn created_here(&self, root: &Root) -> bool {
        root.creation().node == self.node
    }

    pub(crate) fn row(&self, session: SessionId) -> Option<&Row> {
        self.rows.get(&session)
    }

    pub(crate) fn rows(&self) -> impl Iterator<Item = (SessionId, &Row)> {
        self.rows.iter().map(|(session, row)| (*session, row))
    }

    /// The unarchived rows under each parent, in identity order.
    fn unarchived_children(&self) -> BTreeMap<SessionId, Vec<SessionId>> {
        let mut children: BTreeMap<SessionId, Vec<SessionId>> = BTreeMap::new();
        for (session, row) in &self.rows {
            if let (Some(parent), false) = (row.parent, row.archived) {
                children.entry(parent).or_default().push(*session);
            }
        }
        children
    }
}

/// The changes that make `local` follow `control`; none when it already does.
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
pub fn align(control: &Control, local: &Local) -> Vec<LocalWrite> {
    let mut writes = Vec::new();
    let mut materialized = Vec::new();
    let mut children = None;
    for listing in control.roots() {
        let root = &listing.root;
        match (local.row(root.id()), listing.archived_at) {
            (Some(row), Some(at)) if !row.archived => {
                let children = children.get_or_insert_with(|| local.unarchived_children());
                let reference = root.reference();
                let mut pending = vec![root.id()];
                while let Some(session) = pending.pop() {
                    writes.push(LocalWrite::Archive(ArchivedWithRoot {
                        session,
                        root: reference.clone(),
                        at,
                    }));
                    pending.extend(children.get(&session).into_iter().flatten().rev());
                }
            }
            (None, None) if local.created_here(root) => {
                materialized.push(LocalWrite::Materialize(root.clone()));
            }
            // The row already follows, or the root needs none here.
            (Some(_) | None, _) => {}
        }
    }
    writes.extend(materialized);
    writes
}
