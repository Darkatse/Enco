//! Commands to the control plane, and the decision each one receives.
use crate::Root;
use enco_core::{CommandId, DateTime, Registration, RegistrationId, SessionId, Utc};
use serde::{Deserialize, Serialize};

/// One request to the control plane, decided once, however often it arrives.
///
/// A command carries every time and identity its effect needs, so each node writes the same
/// records for it. What it carries agrees with itself by construction; a decision judges it only
/// against the records so far.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Command {
    /// Derived from what caused the command, or taken once per request and kept across retries.
    pub id: CommandId,
    /// What it asks for.
    pub body: CommandBody,
}

impl Command {
    /// The command that founds a Space, under the identity every founding carries.
    pub fn found() -> Self {
        Self {
            id: CommandId::FOUNDING,
            body: CommandBody::Found,
        }
    }
}

/// What a command asks the control plane to record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CommandBody {
    /// Found the Space: the first record of its control plane. Accepted while it is unfounded.
    Found,
    /// Give a name a root. Accepted unless the root's identity is already listed.
    CreateRoot {
        /// The root to list when the name is free, or when `if_taken` lets it take another.
        root: Root,
        /// What to do when an unarchived root holds the name.
        if_taken: IfTaken,
    },
    /// Archive a root, releasing its name. Accepted for every listed root.
    ArchiveRoot {
        /// The root to archive.
        root: SessionId,
        /// The time the archive records.
        at: DateTime<Utc>,
    },
    /// Record a registration. Accepted only when its number follows the latest one.
    Register(Registration),
}

/// What creating a root does when an unarchived root already holds its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IfTaken {
    /// Use the root that holds the name; nothing is listed.
    Reuse,
    /// List the new root under the first of `name-2`, `name-3`, … that is free.
    Suffix,
}

/// How the control plane decided a command: what accepting it recorded, or why it was rejected.
///
/// The decision is recorded with the command's identity. A command that arrives again changes
/// nothing, and its sender reads the first decision.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Decision {
    /// The Space exists from this record on.
    Founded,
    /// The root to use: the one the command listed, under its name or a numbered one, or the
    /// root that already held the name.
    Root {
        /// The root's identity; the directory has its record.
        root: SessionId,
    },
    /// The root's archive was recorded.
    Archived,
    /// The root was archived before; nothing was recorded.
    AlreadyArchived,
    /// The registration was recorded under the number it carried.
    Registered,
    /// Nothing but this decision was recorded.
    Rejected {
        /// What stood against the command.
        reason: Rejection,
    },
}

/// What in the records so far stood against a command.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Rejection {
    /// A Space is founded once.
    AlreadyFounded,
    /// Nothing is accepted before the Space is founded.
    NotFounded,
    /// A root with this identity is already listed.
    RootListed,
    /// The directory lists no such root.
    UnknownRoot,
    /// The registration's number does not follow the latest one.
    NotNext {
        /// The latest registration when the command was decided; absent before the first.
        latest: Option<RegistrationId>,
    },
}

impl From<Rejection> for Decision {
    fn from(reason: Rejection) -> Self {
        Self::Rejected { reason }
    }
}
