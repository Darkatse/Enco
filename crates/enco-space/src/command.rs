//! Commands to the control plane, and the decision each one receives.
use crate::Root;
use enco_core::{
    CommandId, DateTime, IfTaken, Member, NodeId, Registration, RegistrationId, SecretName,
    SessionId, Utc,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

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
    /// The command that founds a Space with `founder` as its first member, under the identity
    /// every founding carries.
    pub fn found(founder: Member) -> Self {
        Self {
            id: CommandId::FOUNDING,
            body: CommandBody::Found { founder },
        }
    }
}

/// What a command asks the control plane to record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CommandBody {
    /// Found the Space: the first record of its control plane. Accepted while it is unfounded.
    Found {
        /// The node that founds it, the Space's first member.
        founder: Member,
    },
    /// Make a node a member of the Space.
    ///
    /// Accepted when no member has its name and the command carries every secret that holds a
    /// value, sealed anew to the members and the node. A node that is a member under the same
    /// record has joined already, and nothing is recorded.
    Join {
        /// The node's record.
        member: Member,
        /// The value of every secret that holds one, by the secret's name.
        secrets: BTreeMap<SecretName, Resealed>,
    },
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
    /// Give a secret's name a new value. Accepted only when the value is sealed to exactly the
    /// members.
    SetSecret {
        /// The secret's name.
        name: SecretName,
        /// The value, sealed by the node that set it.
        sealed: Sealed,
    },
    /// Remove a secret's value. Accepted only while the name holds one.
    RemoveSecret {
        /// The secret's name.
        name: SecretName,
    },
}

/// A value sealed to members of the Space: one ciphertext each of them can open.
///
/// The node that sets the value seals it once, and every node keeps the ciphertext as it is.
/// Sealing is randomized, so two sealings of one value differ.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Sealed {
    /// The members that can open it.
    pub to: BTreeSet<NodeId>,
    /// The sealed value, in the text form only a secrets store reads.
    pub ciphertext: String,
}

/// A secret's value sealed anew for a change of the members: the same value, for other nodes.
///
/// The node that prepares the change opens each value and seals it to the members the change
/// leaves, so the new member set can open every secret from the record that changes it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Resealed {
    /// The version of the value that was sealed. Sealing a value anew does not change it.
    pub version: u64,
    /// The value, sealed to the members the command leaves.
    pub sealed: Sealed,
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
    Registered {
        /// The registration's number.
        registration: RegistrationId,
    },
    /// The node is a member from this record on, and every secret is sealed to it as well.
    Joined,
    /// The node was a member under the same record; nothing was recorded.
    AlreadyJoined,
    /// The secret's value was recorded.
    SecretSet {
        /// The version the value has: one more than the name's latest, starting at one.
        version: u64,
    },
    /// The secret's value was removed; the name keeps counting its versions.
    SecretRemoved,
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
    /// The node is a member under another record.
    MemberDiffers,
    /// Another member has the name.
    NameTaken,
    /// The secrets the command carries, with their versions, are not those that hold a value: a
    /// secret was set or removed after the command read them.
    SecretsChanged,
    /// A value is not sealed to exactly the members as the command would leave them.
    SealedToOthers,
    /// The name holds no value: it was never set, or its value was removed.
    NoSecret,
}

impl From<Rejection> for Decision {
    fn from(reason: Rejection) -> Self {
        Self::Rejected { reason }
    }
}
