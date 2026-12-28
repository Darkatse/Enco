//! Which nodes of the Space are in contact with one another, as a node can tell.
use enco_core::*;

/// How this node stands with its Space's control plane, and which others are away.
///
/// While this node is out of contact it says nothing of the others: what it has read of them may be
/// long out of date.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct Contact {
    /// Whether this node is in contact.
    pub here: ContactHere,
    /// The other nodes that are away, in the order of their identities.
    pub absent: Vec<AbsentNode>,
    /// The other nodes that were away before, and have been in contact for a while since.
    pub back: Vec<NodeRef>,
}

/// Whether this node is in contact with the control plane.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ContactHere {
    /// It is, or was not confirmed only just now.
    #[default]
    Steady,
    /// It lost contact a while ago, or has had none since Enco started.
    Lost(LostContact),
    /// It is again, and not yet for so long that it would count as steady.
    Regained,
}

/// Since when a node is out of contact, and what becomes of what it holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct LostContact {
    /// Since when, by its own clock.
    pub since: DateTime<Utc>,
    /// Until when it goes on with the trees it holds, unless contact is back by then.
    pub until: DateTime<Utc>,
    /// Whether that time has come: nothing is written to those trees any more, which wait until
    /// contact is back or another node takes them over.
    pub trees_wait: bool,
}

/// A node that is away.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct AbsentNode {
    /// The node, under the name it has or had.
    pub node: NodeRef,
    /// Which of its absences this one is.
    pub absence: AbsenceId,
    /// Since when nothing was heard from it.
    pub since: DateTime<Utc>,
    /// Until when what it holds stays with it, unless it is back by then, by this node's clock.
    pub until: DateTime<Utc>,
    /// Whether that time has come: it goes on with nothing it held, and its trees may be taken
    /// over.
    pub gone: bool,
    /// What the Space expects of it.
    pub kind: AbsentKind,
}

/// What the Space expects of a node that is away.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AbsentKind {
    /// It is a full node that is away often, such as a laptop: nothing is wrong.
    OftenOffline,
    /// It is a full node that is meant to be there all the time.
    AlwaysOn,
    /// It only votes, and is meant to be there all the time.
    Witness,
    /// It was removed from the Space, and never comes back.
    Removed,
}

impl AbsentKind {
    /// Whether the Space misses the node: it is meant to be there all the time, so the owner may
    /// want to know that it is away.
    pub fn is_missed(self) -> bool {
        match self {
            Self::AlwaysOn | Self::Witness => true,
            Self::OftenOffline | Self::Removed => false,
        }
    }
}

impl Contact {
    /// How `node` is away; none while it is in contact, as far as this node can tell.
    pub fn absence_of(&self, node: NodeId) -> Option<&AbsentNode> {
        self.absent.iter().find(|absent| absent.node.id == node)
    }

    /// Whether `node` is away for so long that its trees may be taken over.
    pub fn is_gone(&self, node: NodeId) -> bool {
        self.absence_of(node).is_some_and(|absent| absent.gone)
    }

    /// How this node is out of contact; none while it is in contact.
    pub fn lost(&self) -> Option<LostContact> {
        match self.here {
            ContactHere::Lost(lost) => Some(lost),
            ContactHere::Steady | ContactHere::Regained => None,
        }
    }

    /// As [`Self::lost`], once the trees this node holds wait for contact.
    pub fn trees_wait(&self) -> Option<LostContact> {
        self.lost().filter(|lost| lost.trees_wait)
    }
}
