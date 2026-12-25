//! What the holder of a tree of Sessions commits to it, in the one order every copy follows.
use crate::{
    DateTime, Entry, EntryBody, Epoch, Event, EventBody, EventId, EventSource, Halt, SessionId,
    SessionRef, Utc,
};
use serde::{Deserialize, Serialize};

/// Where a commit stands among those of its tree: they are numbered from one on in each
/// generation of the tree's hold, without a gap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct TreePos {
    /// Ownership generation the commit was made in.
    pub epoch: Epoch,
    /// The commit's number within the generation.
    pub number: u64,
}

/// One commit to a tree: a root with every Session under it.
///
/// The commits of a tree up to one position, with the root's creation record, give every row and
/// Log of the tree as its holder had them then.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TreeCommit {
    /// Where it stands in the tree.
    pub pos: TreePos,
    /// What it did.
    pub change: TreeChange,
}

/// What one commit did to its tree.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TreeChange {
    /// A Session's Log got entries.
    Appended {
        /// The Session whose Log it is.
        session: SessionId,
        /// The entries, at least one, in the order of the Log.
        entries: Vec<Entry>,
    },
    /// A child was archived, with every Session under it that was not.
    ChildArchived(Archive),
}

/// An archive as it was recorded: every halt it brings follows from it.
///
/// It is recorded where the archived Session's name was given out: a root's by the control plane,
/// a child's among the commits of its tree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
    /// `top` gets it from whoever recorded the archive, not from whoever asked for it: a root from
    /// the control plane, a child from its parent. A Session under `top` gets it as it does any halt
    /// that is passed down the tree. However often a node derives it, the Inbox takes it once.
    pub fn halt(&self, session: SessionId) -> Event {
        let top = Event {
            id: EventId::archive_halt(self.top.id),
            session: self.top.id,
            source: if self.top.name.is_root() {
                EventSource::ControlPlane
            } else {
                EventSource::Parent
            },
            body: EventBody::Halt(Halt {
                root: self.top.clone(),
                by: self.by.clone(),
            }),
            received_at: self.at,
        };
        if session == self.top.id {
            top
        } else {
            top.passed_down(session)
        }
    }
}

impl TreeChange {
    /// The facts it appended to a Log; none for an archive.
    pub fn facts(&self) -> impl Iterator<Item = &EntryBody> {
        let entries = match self {
            Self::Appended { entries, .. } => entries.as_slice(),
            Self::ChildArchived(_) => &[],
        };
        entries.iter().map(|entry| &entry.body)
    }
}
