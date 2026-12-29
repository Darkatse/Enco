//! Commands to the control plane: what each asks it to record.
use crate::Root;
use enco_core::{
    AbsenceId, Addresses, ChannelAccount, CommandId, CommitPos, DateTime, Epoch, HolderChangeCause,
    IfTaken, Member, MemoryId, NodeId, Registration, Relay, Sealed, SecretName, SessionId,
    Statement, Uptime, Utc,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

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
        /// The node that founds it, the Space's first member: a full node.
        founder: Member,
    },
    /// Make a node a member of the Space.
    ///
    /// Accepted when no member has its name or runs a relay at the URL its record declares, and
    /// the command carries the secrets as [`Resealed`] says. A node that is a member under the same
    /// record has joined already, and nothing is recorded. A node that was removed does not join
    /// again.
    Join {
        /// The node's record.
        member: Member,
        /// The secrets sealed to the full nodes and the node, by the secret's name; none for a
        /// witness.
        secrets: BTreeMap<SecretName, Resealed>,
    },
    /// Remove a member from the Space, releasing its name and its relay's URL.
    ///
    /// Accepted for a member that has no vote, when the command carries the secrets as
    /// [`Resealed`] says. A node removed before stays as it was removed, and nothing is recorded.
    ///
    /// The node is absent from then on for good, unless it is already: it hears nothing more, so
    /// the trees it holds are taken over as those of any node that is away.
    RemoveMember {
        /// The member to remove.
        node: NodeId,
        /// The time the removal records.
        at: DateTime<Utc>,
        /// The secrets sealed to the full nodes that remain, by the secret's name; none for a
        /// witness.
        secrets: BTreeMap<SecretName, Resealed>,
    },
    /// Change what a member declares of itself: what the command gives takes the place of what the
    /// member declared before.
    ///
    /// Accepted when the node is a member, no other member runs a relay at the same URL, and an
    /// uptime is given for a full node alone. What is refused changes nothing at all, and a
    /// declaration that changes nothing records nothing.
    UpdateMember {
        /// The member whose record changes.
        node: NodeId,
        /// Where the other members dial it from now on; none leaves its addresses as they are.
        addresses: Option<Addresses>,
        /// What becomes of the relay it runs for the Space.
        relay: RelayChange<Relay>,
        /// Whether its machine is there all the time from now on; none leaves that as it is.
        uptime: Option<Uptime>,
    },
    /// Have these members vote on the order of commands from now on, and no other.
    ///
    /// Accepted when each is a member, their number is odd, and full nodes are more than half of
    /// them: so whichever of them come to a majority, a full node is among them. A list that names
    /// those that vote already records nothing.
    SetVoters {
        /// Every member that is to vote.
        voters: BTreeSet<NodeId>,
    },
    /// Record that a member is out of contact with the rest of the Space.
    ///
    /// Accepted for a member that is not absent already, whoever noticed it.
    BeginAbsence {
        /// The member that is out of contact.
        node: NodeId,
        /// Since when nothing was heard from it.
        since: DateTime<Utc>,
    },
    /// Record that a member is back, which it says itself. Accepted while it is in that absence.
    EndAbsence {
        /// The absence that ends.
        absence: AbsenceId,
        /// The time the member was back.
        at: DateTime<Utc>,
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
    /// Accepted for an unarchived root in the hold the command names, when the node is a full node
    /// and does not hold the tree already. So of two changes prepared in one hold only the first
    /// takes effect, and one that arrives late takes none. A takeover that goes by an absence is
    /// accepted only while the holder is in that one.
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
    /// Have a node hold a channel account from now on.
    ///
    /// Accepted for a full node, in the hold the command names, when no other node holds the
    /// account or the one that does is in the absence the command goes by. So of several nodes
    /// that ask at once only the first gets it, and a command that arrives late does nothing.
    TakeAccount {
        /// The account to hold.
        account: ChannelAccount,
        /// The latest hold of the account, which the new one follows; none when no node ever held
        /// it.
        after: Option<Epoch>,
        /// The node that is to hold it.
        node: NodeId,
        /// The absence of the node that holds it, when the command goes by that.
        absence: Option<AbsenceId>,
    },
    /// Record that the node that holds a channel account let go of it.
    ///
    /// Accepted while the account is in the hold the command names.
    ReleaseAccount {
        /// The account that was let go of.
        account: ChannelAccount,
        /// The hold that ends.
        held: Epoch,
        /// The last commit to the account, which the node makes none after; none when there never
        /// was one.
        end: Option<CommitPos>,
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
    /// Give a secret's name a new value. Accepted only when the value is sealed to exactly the full
    /// nodes.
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
    /// Save a memory. Accepted unless there is one with its identity.
    SaveMemory {
        /// The identity it is to have.
        id: MemoryId,
        /// What it says.
        text: Statement,
        /// Whether every Round is to be offered it.
        pinned: bool,
        /// The time it records.
        at: DateTime<Utc>,
    },
    /// Correct a memory: what the command gives takes the place of what the memory had.
    ///
    /// Accepted while there is a memory with the identity. A correction that changes nothing
    /// records nothing.
    UpdateMemory {
        /// The memory to correct.
        id: MemoryId,
        /// What it says from now on; none leaves its text as it is.
        text: Option<Statement>,
        /// Whether every Round is offered it from now on; none leaves that as it is.
        pinned: Option<bool>,
        /// The time the correction records.
        at: DateTime<Utc>,
    },
    /// Forget a memory, which deletes its record. Accepted while there is one with the identity.
    ForgetMemory {
        /// The memory to forget.
        id: MemoryId,
    },
}

/// What a declaration does to the relay a member runs.
///
/// `R` is what is known of the relay to run: its URL when the owner asks for it, and its record,
/// with the certificate, once the member has issued one.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RelayChange<R> {
    /// Keep the relay it runs, or keep running none.
    #[default]
    Keep,
    /// Run this one, in place of the one before.
    Run(R),
    /// Run no relay.
    Stop,
}

/// A secret's value sealed anew for a change of the members: the same value, for other nodes.
///
/// A command that changes who the full nodes are carries every secret that holds a value. The node
/// that prepares it opens each value and seals it to the full nodes the change leaves, so exactly
/// those can open every secret from the record that changes them. A command that leaves the full
/// nodes as they are carries none.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Resealed {
    /// The version of the value that was sealed. Sealing a value anew does not change it.
    pub version: u64,
    /// The value, sealed to the full nodes the command leaves.
    pub sealed: Sealed,
}
