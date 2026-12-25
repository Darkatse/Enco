//! A root Session's creation record and its entry in the root directory.
use enco_core::{Binding, Creation, DateTime, NodeId, SessionId, SessionName, SessionRef, Utc};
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

    /// Who holds the root, with every Session under it: the node it was created to run on.
    pub fn binding(&self) -> Binding {
        Binding::first(self.0.node)
    }

    /// Whether `node` holds the root, with every Session under it.
    pub fn held_by(&self, node: NodeId) -> bool {
        self.binding().node == node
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

/// One entry of the root directory: a root, and when it was archived.
///
/// Entries are never removed. An archived root keeps its entry and gives up its name.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RootRecord {
    /// The root's creation record.
    pub root: Root,
    /// The time its archive recorded; absent while it holds its name.
    pub archived_at: Option<DateTime<Utc>>,
}

impl RootRecord {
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
