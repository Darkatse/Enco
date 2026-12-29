//! Why a storage operation, a commit precondition, or an operation across the Space failed.
//!
//! Local reads and writes fail only with [`StoreError`]. Operations that cross the Space keep
//! their own failure types: [`SubmitError`] for commands submitted to the control plane, and
//! [`FetchError`] for content asked of other members.
use super::{ContentKind, Unavailable};
use enco_core::*;
use std::fmt;

/// A failed local storage operation or commit precondition of this node's store.
#[derive(Debug, Clone, thiserror::Error)]
pub enum StoreError {
    /// A Commit must append at least one fact.
    #[error("commit must contain at least one entry")]
    EmptyCommit,
    /// The tree is no longer held as the writer took it to be: another node holds it, or this one
    /// does again.
    #[error(
        "session {session} is fenced: its tree is held as {binding:?}, not in hold {epoch:?} here"
    )]
    Fenced {
        /// The Session written to.
        session: SessionId,
        /// Who holds its tree.
        binding: Binding,
        /// The hold the writer took the tree to be in.
        epoch: Epoch,
    },
    /// This node holds the tree, and has been out of contact for too long to write to it: another
    /// node may take it over.
    ///
    /// Nothing was written. Once contact is back, and no other node has the tree, the same write
    /// goes through.
    #[error(
        "this node has been out of contact with the rest of your Space for too long, so nothing changes in the Sessions it holds until contact is back"
    )]
    OutOfContact,
    /// This node does not hold the channel account in that hold: another node took it over, or this
    /// one let go of it. Nothing was written.
    #[error("channel account {account} is not held here in hold {epoch:?} any more")]
    AccountNotHeld {
        /// The account written to.
        account: ChannelAccount,
        /// The hold the writer took the account to be in.
        epoch: Epoch,
    },
    /// The append would leave a gap or overwrite a fact.
    #[error("session {session}: expected next position {expected:?}, got {got:?}")]
    OutOfOrder {
        /// Session being committed.
        session: SessionId,
        /// Required next Log position.
        expected: LogPos,
        /// Position supplied by the writer.
        got: LogPos,
    },
    /// Input consumption does not match accepted facts.
    #[error("inbox: {0}")]
    Inbox(String),
    /// The target Session does not exist.
    #[error("unknown session {0}")]
    UnknownSession(SessionId),
    /// A Session's facts name a schedule it never created.
    #[error("session {session} has no schedule {schedule}")]
    UnknownSchedule {
        /// Session whose commit names the schedule.
        session: SessionId,
        /// Schedule it never created.
        schedule: ScheduleId,
    },
    /// Immutable bytes are missing or do not match their address.
    #[error("blob {0} is corrupt or missing")]
    Blob(ContentHash),
    /// Recorded evidence is missing or does not match its address.
    #[error("evidence {0} is corrupt or missing")]
    Evidence(ContentHash),
    /// A plan or one of its storage dependencies is missing or fails content verification.
    #[error("plan {hash}: {reason}")]
    Plan {
        /// Address of the complete plan being restored.
        hash: ContentHash,
        /// The missing dependency or invalid stored content.
        reason: String,
    },
    /// Component bytes are missing or do not match their address.
    #[error("artifact {0} is corrupt or missing")]
    Artifact(ContentHash),
    /// A referenced registry record does not exist.
    #[error("unknown generation {0}")]
    UnknownGeneration(GenerationId),
    /// The storage engine or filesystem operation failed.
    #[error("storage failed: {0}")]
    Backend(String),
}

impl StoreError {
    /// A failure of the storage engine or filesystem, as `reason` describes it.
    pub fn backend(reason: impl fmt::Display) -> Self {
        Self::Backend(reason.to_string())
    }
}

/// Content this node lacks and obtained from no other member: none that answered holds it.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("this node lacks {kind} {hash}, and no other node gave it{}", self.unanswered())]
pub struct Unobtained {
    /// Which kind of content was asked for.
    pub kind: ContentKind,
    /// The address of the content this node lacks.
    pub hash: ContentHash,
    /// The members that could not be asked or did not answer, by name; empty when every
    /// other member answered, or there is none.
    pub unreached: Vec<NodeName>,
}

impl Unobtained {
    /// The members that gave no answer, as the end of a clause that names them; empty when each
    /// did.
    pub(crate) fn unanswered(&self) -> String {
        if self.unreached.is_empty() {
            return String::new();
        }
        let names = self.unreached.iter().map(|node| format!("`{node}`"));
        format!(
            "; no answer came from {}",
            names.collect::<Vec<_>>().join(", ")
        )
    }
}

/// Why reading content by address, asking other members when this node lacks it, failed.
#[derive(Debug, Clone, thiserror::Error)]
pub enum FetchError {
    /// No member gave the bytes.
    #[error(transparent)]
    Unobtained(#[from] Unobtained),
    /// This node's own store failed reading or storing the bytes.
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// What is known to have happened to a command whose decision this node does not have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandEffect {
    /// Nothing was written to the control plane.
    Nothing,
    /// The command was taken, or may have been: it may have taken effect, or may yet.
    Unknown,
}

/// Why this node has no decision of the control plane on a command, while its own store is whole.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ControlError {
    /// The control plane takes no command from this node now: nothing happened.
    #[error(transparent)]
    Unavailable(#[from] Unavailable),
    /// The member that was to record the command took nothing, so nothing happened. The failure is
    /// that member's: this node's store is whole.
    #[error("`{node}` was to record this and took nothing: {cause}")]
    TookNothing {
        /// The member, where the failure is to be looked into.
        node: NodeName,
        /// Why it took nothing.
        cause: NotTaken,
    },
    /// No member took the command in time, though this node reaches as many as it takes: nothing
    /// happened.
    #[error(
        "no node took this within {seconds} seconds, so nothing happened; the nodes that vote may be out of contact with one another"
    )]
    Unclaimed {
        /// How long this node tried.
        seconds: u64,
    },
    /// The control plane took the command, or may have, and no decision reached this node.
    ///
    /// Whether it was decided is not known here: it may have taken effect, or may yet.
    #[error(
        "no decision on command {command} reached this node: {reason}; it may have taken effect, or may yet"
    )]
    DecisionUnknown {
        /// The command it took, or may have.
        command: CommandId,
        /// Why no decision reached this node.
        reason: String,
    },
}

impl ControlError {
    /// What is known to have happened to the command.
    pub fn effect(&self) -> CommandEffect {
        match self {
            Self::Unavailable(_) | Self::TookNothing { .. } | Self::Unclaimed { .. } => {
                CommandEffect::Nothing
            }
            Self::DecisionUnknown { .. } => CommandEffect::Unknown,
        }
    }
}

/// Why an operation that submits a command to the control plane failed.
#[derive(Debug, Clone, thiserror::Error)]
pub enum SubmitError {
    /// This node has no decision of the control plane on the command.
    #[error(transparent)]
    Control(#[from] ControlError),
    /// This node's own store failed.
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl SubmitError {
    /// Whether the command was taken, or may have been, and its decision is not known here.
    pub fn decision_unknown(&self) -> bool {
        matches!(self, Self::Control(error) if error.effect() == CommandEffect::Unknown)
    }
}

/// Why a member took nothing of a command it was handed to record.
///
/// Its text speaks of that member, so whoever shows it names the member first.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NotTaken {
    /// A fault of its store kept it from taking the command.
    #[error("{reason}")]
    Failed {
        /// The fault, as that member gives it.
        reason: String,
    },
    /// It went on lacking content the command names until the handoff ended.
    #[error("it still lacked content the command names")]
    Lacking,
}
