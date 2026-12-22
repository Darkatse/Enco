//! The Sessions a node knows: how the owner names one, where it is, and why there is none to act
//! on.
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

/// Where a Session is, as this node knows it: here, or a root that another node holds.
///
/// It serializes as what it contains; only a root another node holds has a `holder`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(untagged)]
pub enum Located<T> {
    /// This node holds the Session; what was asked about it.
    Here(T),
    /// Another node holds it; what the root directory says of it.
    Elsewhere(RootElsewhere),
}

impl<T> Located<T> {
    /// What is here; none for a root another node holds.
    pub fn here(self) -> Option<T> {
        match self {
            Self::Here(here) => Some(here),
            Self::Elsewhere(_) => None,
        }
    }

    /// The same place, with `f` applied to what is here.
    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> Located<U> {
        match self {
            Self::Here(here) => Located::Here(f(here)),
            Self::Elsewhere(root) => Located::Elsewhere(root),
        }
    }
}

/// A root another node holds, as the root directory lists it while it is unarchived: this node has
/// neither a row nor a Log for it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct RootElsewhere {
    /// The root's identity.
    pub id: SessionId,
    /// The root's name.
    pub name: SessionName,
    /// When it was created.
    pub created_at: DateTime<Utc>,
    /// The node that holds it.
    pub holder: Holder,
}

/// The other node that holds a root.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Holder {
    /// The node's name in the Space, or the one it had.
    pub name: NodeName,
    /// Whether the node was removed from the Space: then no member runs the root.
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
    /// A child Session that does not exist yet; only its parent creates it.
    #[error("child Session {0} does not exist; only its parent can create it")]
    ChildNotFound(SessionName),
    /// Another node holds the root, so this node has neither the Session nor its children.
    #[error(
        "session {} is held by {}: {}, or open a root under another name here",
        .0.name,
        .0.holder,
        if .0.holder.removed { "archive it to free its name" } else { "use it on that node" }
    )]
    HeldElsewhere(RootElsewhere),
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
    /// Empty when the history is on another node, or when there is none.
    pub ids: Vec<SessionId>,
}

impl SessionArchived {
    /// The answer about `session`, which this node holds.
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
