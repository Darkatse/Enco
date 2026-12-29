//! How the control plane decides a command: what each comes to, and what is recorded of it.
use crate::ControlWrite;
use enco_core::{AbsenceId, Epoch, MemoryId, NodeId, RegistrationId, RelayUrl, SessionId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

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
    /// The node that was to hold the tree is no full node of the Space.
    NotFullNode,
    /// The node that was to hold the tree holds it already.
    HoldsAlready,
    /// The node that holds the tree is not in the absence that the takeover goes by: it is back.
    HolderBack,
}

/// Why a node was not given a channel account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TakeAccountRejection {
    /// The hold the command was to follow is not the latest: another began since.
    AnotherHold,
    /// The node that was to hold the account is no full node of the Space.
    NotFullNode,
    /// Another node holds the account, and is not in the absence that the command goes by.
    HeldElsewhere,
}

/// Why it was not recorded that a node let go of a channel account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReleaseAccountRejection {
    /// The account is not in that hold, which has ended or never was.
    NotHeld,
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
    /// The node is a member from this record on, and when it is a full node, every secret that
    /// holds a value is sealed to it as well.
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
    /// The secrets the command carries, with their versions, are not those it is to seal anew: a
    /// secret was set or removed after the command read them.
    SecretsChanged,
    /// A value is not sealed to exactly the full nodes the change leaves.
    RecipientsMismatch,
}

/// Why a change of what a member declares of itself was rejected.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateMemberRejection {
    /// No member has the identity.
    UnknownMember,
    /// Another member already runs a relay there.
    RelayTaken {
        /// Where the member would have run its relay.
        url: RelayUrl,
    },
    /// An uptime was given for a witness, which is expected to be there all the time.
    Witness,
}

/// Why a list of the members that are to vote was rejected.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SetVotersRejection {
    /// These nodes on the list are no members.
    NotMembers {
        /// The nodes, at least one.
        nodes: BTreeSet<NodeId>,
    },
    /// The list names an even number of members, or none.
    Even,
    /// Half of the list or more only vote.
    TooManyWitnesses,
}

/// Why a member was not recorded as absent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BeginAbsenceRejection {
    /// No member has the identity.
    UnknownMember,
    /// The member's latest absence has not ended, so there is nothing to add.
    AbsentAlready,
}

/// Why a member was not recorded as back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EndAbsenceRejection {
    /// No member has the identity.
    UnknownMember,
    /// It is not in that absence, which has ended or never was.
    NotAbsent,
}

/// Why a request to set a Space secret was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SetSecretRejection {
    /// The value's recipients are not exactly the Space's full nodes now.
    RecipientsMismatch,
}

/// Why a request to remove a Space secret was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemoveSecretRejection {
    /// The secret holds no active value: it was never set or was already removed.
    NoSecret,
}

/// Why a request to save a memory was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SaveMemoryRejection {
    /// There is a memory with this identity.
    AlreadyExists,
}

/// Why a request to correct a memory was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateMemoryRejection {
    /// No memory has the identity: none was saved with it, or it was forgotten.
    UnknownMemory,
}

/// Why a request to forget a memory was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ForgetMemoryRejection {
    /// No memory has the identity: none was saved with it, or it was forgotten before.
    UnknownMemory,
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
    /// Giving a node a channel account: the hold it began, with the account's new record.
    TakeAccount(Outcome<Epoch, TakeAccountRejection>),
    /// A node letting go of a channel account, with the account's new record.
    ReleaseAccount(Outcome<(), ReleaseAccountRejection>),
    /// Withdrawing a command that was not decided.
    Withdrawn,
    /// Offering a registration: the number it is recorded under, with the row that records it.
    Register(Outcome<RegistrationId, RegisterRejection>),
    /// A node joining the Space, with its member row and every value sealed anew when it joined
    /// now.
    Join(Outcome<Joined, JoinRejection>),
    /// Removing a member, with its removal and every value sealed anew when it was removed now.
    RemoveMember(Outcome<(), RemoveMemberRejection>),
    /// Changing what a member declares of itself, with a row for where it is reached and one for
    /// its uptime, each when the declaration changes it.
    UpdateMember(Outcome<(), UpdateMemberRejection>),
    /// Naming the members that vote, with a row for each that votes now or no longer does.
    SetVoters(Outcome<(), SetVotersRejection>),
    /// Recording a member as absent: the absence, with the row that begins it.
    BeginAbsence(Outcome<AbsenceId, BeginAbsenceRejection>),
    /// Recording a member as back, with the row that ends its absence.
    EndAbsence(Outcome<(), EndAbsenceRejection>),
    /// Setting a Space secret: the version the value has, with the name's new record.
    SetSecret(Outcome<u64, SetSecretRejection>),
    /// Removing a Space secret's value, with the name's record that holds none.
    RemoveSecret(Outcome<(), RemoveSecretRejection>),
    /// Saving a memory: its identity, with its record.
    SaveMemory(Outcome<MemoryId, SaveMemoryRejection>),
    /// Correcting a memory, with its new record when the correction changes anything.
    UpdateMemory(Outcome<(), UpdateMemoryRejection>),
    /// Forgetting a memory, with the end of its record.
    ForgetMemory(Outcome<(), ForgetMemoryRejection>),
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
            Self::TakeAccount(outcome) => {
                let (result, writes) = outcome.into_parts();
                (Decision::TakeAccount(result), writes)
            }
            Self::ReleaseAccount(outcome) => {
                let (result, writes) = outcome.into_parts();
                (Decision::ReleaseAccount(result), writes)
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
            Self::UpdateMember(outcome) => {
                let (result, writes) = outcome.into_parts();
                (Decision::UpdateMember(result), writes)
            }
            Self::SetVoters(outcome) => {
                let (result, writes) = outcome.into_parts();
                (Decision::SetVoters(result), writes)
            }
            Self::BeginAbsence(outcome) => {
                let (result, writes) = outcome.into_parts();
                (Decision::BeginAbsence(result), writes)
            }
            Self::EndAbsence(outcome) => {
                let (result, writes) = outcome.into_parts();
                (Decision::EndAbsence(result), writes)
            }
            Self::SetSecret(outcome) => {
                let (result, writes) = outcome.into_parts();
                (Decision::SetSecret(result), writes)
            }
            Self::RemoveSecret(outcome) => {
                let (result, writes) = outcome.into_parts();
                (Decision::RemoveSecret(result), writes)
            }
            Self::SaveMemory(outcome) => {
                let (result, writes) = outcome.into_parts();
                (Decision::SaveMemory(result), writes)
            }
            Self::UpdateMemory(outcome) => {
                let (result, writes) = outcome.into_parts();
                (Decision::UpdateMemory(result), writes)
            }
            Self::ForgetMemory(outcome) => {
                let (result, writes) = outcome.into_parts();
                (Decision::ForgetMemory(result), writes)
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
    /// Giving a node a channel account: the hold it began.
    TakeAccount(Result<Epoch, TakeAccountRejection>),
    /// A node letting go of a channel account.
    ReleaseAccount(Result<(), ReleaseAccountRejection>),
    /// Withdrawing the command that carries the identity, which was not decided and never will be.
    Withdrawn,
    /// Offering a registration: the number it was recorded under, the one it carried.
    Register(Result<RegistrationId, RegisterRejection>),
    /// A node joining the Space.
    Join(Result<Joined, JoinRejection>),
    /// Removing a member, which is none from this record on or was none before.
    RemoveMember(Result<(), RemoveMemberRejection>),
    /// Changing what a member declares of itself.
    UpdateMember(Result<(), UpdateMemberRejection>),
    /// Naming the members that vote, which may have changed nothing.
    SetVoters(Result<(), SetVotersRejection>),
    /// Recording a member as absent: the absence.
    BeginAbsence(Result<AbsenceId, BeginAbsenceRejection>),
    /// Recording a member as back.
    EndAbsence(Result<(), EndAbsenceRejection>),
    /// Setting a Space secret: the version the value has, one more than the name's latest,
    /// starting at one.
    SetSecret(Result<u64, SetSecretRejection>),
    /// Removing a Space secret's value; the name keeps counting its versions.
    RemoveSecret(Result<(), RemoveSecretRejection>),
    /// Saving a memory: its identity.
    SaveMemory(Result<MemoryId, SaveMemoryRejection>),
    /// Correcting a memory, which may have changed nothing.
    UpdateMemory(Result<(), UpdateMemoryRejection>),
    /// Forgetting a memory.
    ForgetMemory(Result<(), ForgetMemoryRejection>),
}
