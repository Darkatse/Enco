//! Commands to the control plane, and each command's own outcome and recorded decision.
use crate::{ControlWrite, Root};
use enco_core::{
    Addresses, CommandId, DateTime, Epoch, HolderChangeCause, IfTaken, Member, NodeId,
    Registration, RegistrationId, Relay, Sealed, SecretName, SessionId, Utc,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// One request to the control plane, decided once, however often it arrives.
///
/// A command carries every time and identity its effect needs, so each node writes the same
/// records for it. What it carries agrees with itself by construction; a decision judges it only
/// against the records so far.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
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
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CommandBody {
    /// Found the Space: the first record of its control plane. Accepted while it is unfounded.
    Found {
        /// The node that founds it, the Space's first member.
        founder: Member,
    },
    /// Make a node a member of the Space.
    ///
    /// Accepted when no member has its name or runs a relay at the URL its record declares, and
    /// the command carries every secret that holds a value, sealed anew to the members and the
    /// node. A node that is a member under the same record has joined already, and nothing is
    /// recorded. A node that was removed does not join again.
    Join {
        /// The node's record.
        member: Member,
        /// The value of every secret that holds one, by the secret's name.
        secrets: BTreeMap<SecretName, Resealed>,
    },
    /// Remove a member from the Space, releasing its name and its relay's URL.
    ///
    /// Accepted for a member that has no vote, when the command carries every secret that holds
    /// a value, sealed anew to the members that remain. A node removed before stays as it was
    /// removed, and nothing is recorded.
    RemoveMember {
        /// The member to remove.
        node: NodeId,
        /// The time the removal records.
        at: DateTime<Utc>,
        /// The value of every secret that holds one, by the secret's name.
        secrets: BTreeMap<SecretName, Resealed>,
    },
    /// Have a member declare where the others reach it: the addresses they dial, and the relay
    /// it runs.
    ///
    /// Accepted when the node is a member and no other member runs a relay at the same URL. A
    /// declaration that changes nothing records nothing.
    SetReachability {
        /// The member whose record changes.
        node: NodeId,
        /// Where the other members dial it, in place of what it declared before.
        addresses: Addresses,
        /// The relay it runs for the Space, in place of the one before; none when it runs none.
        relay: Option<Relay>,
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
    /// Have another node hold a tree from now on.
    ///
    /// Accepted for an unarchived root in the hold the command names, when the node is a member and
    /// does not hold the tree already. So of two changes prepared in one hold only the first takes
    /// effect, and one that arrives late takes none.
    ChangeHolder {
        /// The root of the tree.
        root: SessionId,
        /// The hold of the tree that this ends.
        held: Epoch,
        /// The node that is to hold it.
        to: NodeId,
        /// Why the holder changes.
        cause: HolderChangeCause,
    },
    /// Withdraw the command that carries the same identity.
    ///
    /// An identity is decided once, so this leaves nothing for that command to do when it arrives
    /// later.
    ///
    /// Whoever handed a command over and does not know what came of it reads what the identity was
    /// decided as: the command itself, when it came first, or this.
    Withdraw,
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

/// A secret's value sealed anew for a change of the members: the same value, for other nodes.
///
/// The node that prepares the change opens each value and seals it to the members the change
/// leaves, so exactly those can open every secret from the record that changes them.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Resealed {
    /// The version of the value that was sealed. Sealing a value anew does not change it.
    pub version: u64,
    /// The value, sealed to the members the command leaves.
    pub sealed: Sealed,
}

/// What deciding one command yields before its rows are folded: an acceptance with rows, or a
/// rejection with none.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Outcome<A, R> {
    /// The command was accepted with decision `value` and rows `writes` to record and fold.
    Accepted {
        /// What accepting the command decided.
        value: A,
        /// The rows the acceptance adds to the control plane, in write order.
        writes: Vec<ControlWrite>,
    },
    /// The command was rejected and changes no control-plane record.
    Rejected(R),
}

impl<A, R> Outcome<A, R> {
    /// Split into the recorded `Result<A, R>` decision and the rows to write; empty on rejection.
    pub fn into_parts(self) -> (Result<A, R>, Vec<ControlWrite>) {
        match self {
            Self::Accepted { value, writes } => (Ok(value), writes),
            Self::Rejected(reason) => (Err(reason), Vec::new()),
        }
    }
}

/// Why a founding command was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FoundRejection {
    /// A Space is founded once, and an earlier command already founded this one.
    AlreadyFounded,
}

/// Why a request to create a root was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CreateRootRejection {
    /// A root with this identity is already in the root directory.
    AlreadyExists,
}

/// What accepting a request to archive a root did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Archived {
    /// The root's archive was recorded now.
    Now,
    /// The root was archived before; nothing was recorded.
    Already,
}

/// Why a request to archive a root was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArchiveRootRejection {
    /// The root directory holds no entry with this identity.
    UnknownRoot,
}

/// Why a change of a tree's holder was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeHolderRejection {
    /// The root directory holds no entry with the root's identity.
    UnknownRoot,
    /// The root is archived.
    Archived,
    /// The hold the command was to end is not the one the tree is in.
    AnotherHold,
    /// The node that was to hold the tree is no member.
    NotMember,
    /// The node that was to hold the tree holds it already.
    HoldsAlready,
}

/// Why a registration offered to the control plane was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RegisterRejection {
    /// The registration's number does not follow the latest recorded one.
    NotNext {
        /// The latest registration when the command was decided; absent before the first.
        latest: Option<RegistrationId>,
    },
}

/// What accepting a node's request to join the Space did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Joined {
    /// The node is a member from this record on, and every secret that holds a value is sealed
    /// to it as well.
    Now,
    /// The node was a member under the same record before; nothing was recorded.
    Already,
}

/// Why a node's request to join the Space was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JoinRejection {
    /// The node was removed from the Space, which nothing takes back.
    Removed,
    /// The node is already a member under a different record.
    MemberDiffers,
    /// Another member already holds the requested name.
    NameTaken,
    /// Another member already runs a relay at the URL the record declares.
    RelayTaken,
    /// The values the command carries do not fit the Space as it is now.
    Reseal(ResealRejection),
}

/// Why a request to remove a member was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemoveMemberRejection {
    /// The Space has no record of a node with the identity.
    UnknownMember,
    /// The member votes on the order of commands, and only one without a vote is removed.
    Votes,
    /// The values the command carries do not fit the Space as it is now.
    Reseal(ResealRejection),
}

/// Why the values a change of the members carries, sealed anew, were rejected: the Space changed
/// after they were prepared, so the change is prepared again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResealRejection {
    /// The secrets the command carries, with their versions, are not those that hold a value: a
    /// secret was set or removed after the command read them.
    SecretsChanged,
    /// A value is not sealed to exactly the members the change leaves.
    RecipientsMismatch,
}

/// Why a member's declaration of where it is reached was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SetReachabilityRejection {
    /// No member has the identity.
    UnknownMember,
    /// Another member already runs a relay at the URL.
    RelayTaken,
}

/// Why a request to set a Space secret was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SetSecretRejection {
    /// The value's recipients are not exactly the Space's current members.
    RecipientsMismatch,
}

/// Why a request to remove a Space secret was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemoveSecretRejection {
    /// The secret holds no active value: it was never set or was already removed.
    NoSecret,
}

/// How the control plane decided one command, before its rows are folded.
///
/// Only [`Outcome::Accepted`] carries rows to write; [`Self::NotFounded`], [`Self::Withdrawn`] and
/// every rejection carry none in their types.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Decided {
    /// A command other than founding arrived before the Space was founded.
    NotFounded,
    /// Founding the Space, with the rows of its version and of the founder as its first member.
    Found(Outcome<(), FoundRejection>),
    /// Creating a root: the root to use, with the row that lists it when the command listed one.
    CreateRoot(Outcome<SessionId, CreateRootRejection>),
    /// Archiving a root, with the row of its archive when that was recorded now.
    ArchiveRoot(Outcome<Archived, ArchiveRootRejection>),
    /// Changing a tree's holder, with the row that records the change.
    ChangeHolder(Outcome<(), ChangeHolderRejection>),
    /// Withdrawing a command that was not decided.
    Withdrawn,
    /// Offering a registration: the number it is recorded under, with the row that records it.
    Register(Outcome<RegistrationId, RegisterRejection>),
    /// A node joining the Space, with its member row and every value sealed anew when it joined
    /// now.
    Join(Outcome<Joined, JoinRejection>),
    /// Removing a member, with its removal and every value sealed anew when it was removed now.
    RemoveMember(Outcome<(), RemoveMemberRejection>),
    /// A member declaring where it is reached, with the row that records it when the declaration
    /// changes anything.
    SetReachability(Outcome<(), SetReachabilityRejection>),
    /// Setting a Space secret: the version the value has, with the name's new record.
    SetSecret(Outcome<u64, SetSecretRejection>),
    /// Removing a Space secret's value, with the name's record that holds none.
    RemoveSecret(Outcome<(), RemoveSecretRejection>),
}

impl Decided {
    /// Split into the recorded [`Decision`] and the rows to write and fold.
    pub fn into_parts(self) -> (Decision, Vec<ControlWrite>) {
        match self {
            Self::NotFounded => (Decision::NotFounded, Vec::new()),
            Self::Found(outcome) => {
                let (result, writes) = outcome.into_parts();
                (Decision::Found(result), writes)
            }
            Self::CreateRoot(outcome) => {
                let (result, writes) = outcome.into_parts();
                (Decision::CreateRoot(result), writes)
            }
            Self::ArchiveRoot(outcome) => {
                let (result, writes) = outcome.into_parts();
                (Decision::ArchiveRoot(result), writes)
            }
            Self::ChangeHolder(outcome) => {
                let (result, writes) = outcome.into_parts();
                (Decision::ChangeHolder(result), writes)
            }
            Self::Withdrawn => (Decision::Withdrawn, Vec::new()),
            Self::Register(outcome) => {
                let (result, writes) = outcome.into_parts();
                (Decision::Register(result), writes)
            }
            Self::Join(outcome) => {
                let (result, writes) = outcome.into_parts();
                (Decision::Join(result), writes)
            }
            Self::RemoveMember(outcome) => {
                let (result, writes) = outcome.into_parts();
                (Decision::RemoveMember(result), writes)
            }
            Self::SetReachability(outcome) => {
                let (result, writes) = outcome.into_parts();
                (Decision::SetReachability(result), writes)
            }
            Self::SetSecret(outcome) => {
                let (result, writes) = outcome.into_parts();
                (Decision::SetSecret(result), writes)
            }
            Self::RemoveSecret(outcome) => {
                let (result, writes) = outcome.into_parts();
                (Decision::RemoveSecret(result), writes)
            }
        }
    }
}

/// How the control plane decided a command, recorded once under the command's identity.
///
/// A command that arrives again changes nothing, and its sender reads the first decision.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", content = "result", rename_all = "snake_case")]
pub enum Decision {
    /// A command other than founding arrived before the Space was founded.
    NotFounded,
    /// Founding the Space, which exists from this record on.
    Found(Result<(), FoundRejection>),
    /// Creating a root: the root to use, which is the one the command listed, under its name or
    /// a numbered one, or the root that already held the name.
    CreateRoot(Result<SessionId, CreateRootRejection>),
    /// Archiving a root.
    ArchiveRoot(Result<Archived, ArchiveRootRejection>),
    /// Changing a tree's holder.
    ChangeHolder(Result<(), ChangeHolderRejection>),
    /// Withdrawing the command that carries the identity, which was not decided and never will be.
    Withdrawn,
    /// Offering a registration: the number it was recorded under, the one it carried.
    Register(Result<RegistrationId, RegisterRejection>),
    /// A node joining the Space.
    Join(Result<Joined, JoinRejection>),
    /// Removing a member, which is none from this record on or was none before.
    RemoveMember(Result<(), RemoveMemberRejection>),
    /// A member declaring where it is reached.
    SetReachability(Result<(), SetReachabilityRejection>),
    /// Setting a Space secret: the version the value has, one more than the name's latest,
    /// starting at one.
    SetSecret(Result<u64, SetSecretRejection>),
    /// Removing a Space secret's value; the name keeps counting its versions.
    RemoveSecret(Result<(), RemoveSecretRejection>),
}
