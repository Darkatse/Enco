//! A root Session's creation record and its entry in the root directory, with who holds its tree.
use enco_core::{
    Archive, Binding, Creation, DateTime, Epoch, HolderChangeCause, NodeId, SessionId, SessionName,
    SessionRef, Utc,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A root Session's creation record: a [`Creation`] without a parent, named by one segment.
///
/// The root directory holds nothing else, so no decision has to ask whether an entry is a root.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "Creation")]
pub struct Root(Creation);

/// A creation record that names a parent, or whose name has more than one segment.
#[derive(Debug, thiserror::Error)]
#[error("{0} is not a root Session")]
pub struct NotARoot(SessionName);

impl TryFrom<Creation> for Root {
    type Error = NotARoot;

    fn try_from(creation: Creation) -> Result<Self, Self::Error> {
        if creation.parent.is_some() || !creation.name.is_root() {
            return Err(NotARoot(creation.name));
        }
        Ok(Self(creation))
    }
}

impl Root {
    /// The root's identity.
    pub fn id(&self) -> SessionId {
        self.0.id
    }

    /// The root's name, one segment.
    pub fn name(&self) -> &SessionName {
        &self.0.name
    }

    /// The record itself: where the root starts, and the node it was created to run on.
    pub fn creation(&self) -> &Creation {
        &self.0
    }

    /// The root's identity with its name, as its halt names it.
    pub fn reference(&self) -> SessionRef {
        SessionRef {
            id: self.0.id,
            name: self.0.name.clone(),
        }
    }

    /// The same root under its name with `-<number>` appended, which is still one segment.
    pub(crate) fn numbered(&self, number: u64) -> Self {
        Self(Creation {
            name: self.0.name.numbered(number),
            ..self.0.clone()
        })
    }
}

/// One change of the holder of a tree, which began a new hold of it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct HolderChange {
    /// The hold it began: the node that holds the tree from then on, and which hold that is.
    pub binding: Binding,
    /// Why the holder changed.
    pub cause: HolderChangeCause,
}

/// One entry of the root directory: a root, the changes of its tree's holder, and when it was
/// archived.
///
/// Entries are never removed, and what one holds is only added to. An archived root keeps its entry
/// and gives up its name.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RootRecord {
    /// The root's creation record.
    pub root: Root,
    /// Every change of the holder of its tree, in order; none while the node it was created to run
    /// on holds it.
    pub holder_changes: Vec<HolderChange>,
    /// The time its archive recorded; absent while it holds its name.
    pub archived_at: Option<DateTime<Utc>>,
}

impl RootRecord {
    /// Who holds the root, with every Session under it: whom its latest change of holder names, or
    /// the node it was created to run on.
    pub fn binding(&self) -> Binding {
        let latest = self.holder_changes.last();
        latest.map_or(self.root.creation().binding, |change| change.binding)
    }

    /// Whether `node` holds the root, with every Session under it.
    pub fn held_by(&self, node: NodeId) -> bool {
        self.binding().node == node
    }

    /// The node that held the tree in the hold `epoch`; none when it had no such hold yet.
    pub fn holder_in(&self, epoch: Epoch) -> Option<NodeId> {
        let changes = self.holder_changes.iter().map(|change| change.binding);
        std::iter::once(self.root.creation().binding)
            .chain(changes)
            .find(|binding| binding.epoch == epoch)
            .map(|binding| binding.node)
    }

    /// The change that brought the tree to its holder, for a Session whose Log was last written in
    /// the hold `written_in`; none when that is the hold the tree is in.
    ///
    /// It is the latest one, or the latest takeover when there was one since: what the node it took
    /// the tree from had done may be missing from the Log then, wherever the tree went after that.
    pub fn arrival(&self, written_in: Epoch) -> Option<&HolderChange> {
        let since = || {
            let changes = self.holder_changes.iter().rev();
            changes.take_while(|change| change.binding.epoch > written_in)
        };
        let takeover =
            |change: &&HolderChange| matches!(change.cause, HolderChangeCause::Takeover { .. });
        since().find(takeover).or_else(|| since().next())
    }

    /// The root's archive, which takes its whole tree; none while it is not archived.
    pub fn archive(&self) -> Option<Archive> {
        Some(Archive {
            top: self.root.reference(),
            by: None,
            at: self.archived_at?,
        })
    }

    /// The name this root holds while unarchived; none once it is archived.
    pub(crate) fn active_name(&self) -> Option<&SessionName> {
        self.archived_at.is_none().then(|| self.root.name())
    }
}

/// Each name that two of `roots` hold at once, with the two roots in the order given.
pub(crate) fn shared_names<'a>(
    roots: impl IntoIterator<Item = &'a RootRecord>,
) -> Vec<(&'a SessionName, [SessionId; 2])> {
    let mut holders = BTreeMap::new();
    let mut shared = Vec::new();
    for record in roots {
        let Some(name) = record.active_name() else {
            continue;
        };
        if let Some(holder) = holders.insert(name, record.root.id()) {
            shared.push((name, [holder, record.root.id()]));
        }
    }
    shared
}
