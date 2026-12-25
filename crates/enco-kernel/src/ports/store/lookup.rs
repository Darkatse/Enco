//! The Sessions a node knows: how the owner names one, which node holds it, and why there is none
//! to act on.
use enco_core::*;
use std::{fmt, str::FromStr};

/// How the owner names a Session: by its ID, or by the name it has while it is unarchived.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionSelector {
    /// Finds the Session also once it is archived, for its history.
    Id(SessionId),
    /// Finds the unarchived Session that has the name.
    Name(SessionName),
}

impl FromStr for SessionSelector {
    type Err = InvalidSessionName;

    /// Text that reads as an ID is one; any other text is a name.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text.parse() {
            Ok(id) => Ok(Self::Id(id)),
            Err(_) => text.parse().map(Self::Name),
        }
    }
}

impl From<SessionId> for SessionSelector {
    fn from(id: SessionId) -> Self {
        Self::Id(id)
    }
}

impl From<SessionName> for SessionSelector {
    fn from(name: SessionName) -> Self {
        Self::Name(name)
    }
}

impl fmt::Display for SessionSelector {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Id(id) => id.fmt(f),
            Self::Name(name) => name.fmt(f),
        }
    }
}

/// A Session a node knows: one it holds, or its copy of one that another node holds.
#[derive(Debug, Clone, PartialEq)]
pub struct KnownSession {
    /// The Session in its effective view.
    pub session: SessionRecord,
    /// Where it is when another node holds it; none when this node does.
    pub elsewhere: Option<Elsewhere>,
}

/// Where a Session is that another node holds, and how far this node's copy of it goes.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Elsewhere {
    /// The node that holds it.
    pub holder: Holder,
    /// This node's copy of its tree.
    pub copy: TreeCopy,
}

/// This node's copy of a tree that another node holds: its root with every Session under it.
///
/// The copy follows its holder while the two are connected. What the holder did after the copy
/// ends is not known here.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct TreeCopy {
    /// The time of the last commit the copy took; none before the first.
    pub until: Option<DateTime<Utc>>,
    /// Why the copy takes no further commit until the host restarts; none while it follows.
    pub stopped: Option<String>,
}

/// The other node that holds a tree.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Holder {
    /// The node's name in the Space, or the one it had.
    pub name: NodeName,
    /// Whether the node was removed from the Space: then no member runs the tree.
    pub removed: bool,
}

impl fmt::Display for Holder {
    /// The node's name, and that it was removed when it was.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.name.fmt(f)?;
        if self.removed {
            f.write_str(", which was removed from the Space")?;
        }
        Ok(())
    }
}

/// Why a name or an ID given by the owner leads to no Session to act on.
#[derive(Debug, thiserror::Error)]
pub enum SessionLookupError {
    /// The name breaks the rule for name segments.
    #[error(transparent)]
    InvalidName(#[from] InvalidSessionName),
    /// This node knows of no Session that has this ID, or that has or had this name.
    #[error("unknown session {0}")]
    Unknown(SessionSelector),
    /// Only archived Sessions answer to the name or the ID.
    #[error(transparent)]
    Archived(#[from] SessionArchived),
    /// This node knows of no child Session with this name, and only its parent creates it.
    ///
    /// When another node holds the tree, the child may exist and have yet to reach this node.
    #[error("this node knows of no child Session {0}; only its parent can create it")]
    ChildNotFound(SessionName),
    /// Another node holds the Session, and what was asked is done where it is held.
    #[error(
        "session {session} is on {holder}: {}",
        if .holder.removed { "archive its root to free the name" } else { "do this on that node" }
    )]
    HeldElsewhere {
        /// The Session's name.
        session: SessionName,
        /// The node that holds it.
        holder: Holder,
    },
}

/// The answer to whoever acts on an archived Session: it takes no input and no command, and only its
/// history is left.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("session {name} is archived{}", history(.ids))]
pub struct SessionArchived {
    /// The name it had.
    pub name: SessionName,
    /// The archived Sessions meant whose history this node has: several when a name was given that
    /// each of them had.
    ///
    /// Empty when this node has none, as one that joined after the archive.
    pub ids: Vec<SessionId>,
}

impl SessionArchived {
    /// The answer about `session`, whose history this node has.
    pub fn here(session: SessionRef) -> Self {
        Self {
            name: session.name,
            ids: vec![session.id],
        }
    }
}

/// How to read the history of the archived Sessions `ids`; nothing when there are none.
fn history(ids: &[SessionId]) -> String {
    if ids.is_empty() {
        return String::new();
    }
    let ids: Vec<_> = ids.iter().map(ToString::to_string).collect();
    format!("; address its history by ID: {}", ids.join(", "))
}
