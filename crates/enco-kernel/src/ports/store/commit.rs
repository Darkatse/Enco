use crate::StoreError;
use enco_core::*;
use std::sync::Arc;

/// An atomic append of Log facts, Inbox consumption and cross-Session inputs.
#[derive(Clone)]
pub struct Commit {
    /// Ordered facts to append.
    pub entries: Vec<Entry>,
    /// A request plan accepted with the Attempt that refers to it.
    pub plan: Option<Arc<super::PlanWrite>>,
    /// Inputs committed with these facts, in order.
    pub deliveries: Vec<SessionDelivery>,
}

/// One input handed from a Session owner to another Session's Inbox.
#[derive(Clone)]
pub struct SessionDelivery {
    /// Sender-assigned identity and complete input.
    pub event: Event,
    /// Preconditions and whether failed delivery may leave the local facts committed.
    pub kind: SessionDeliveryKind,
}

/// Meaning of a cross-Session write within its owning Session's commit.
#[derive(Clone)]
pub enum SessionDeliveryKind {
    /// A Round's reply or a Run's end; when a halt or archival blocks it, the facts still commit.
    Boundary,
    /// A message's effect is delivery itself; rejection leaves the entire commit unwritten.
    Message,
    /// A delegation's message; rejection leaves the entire commit unwritten.
    ///
    /// The child exists, or the settlement in the same commit creates it from its creation record.
    Delegation {
        /// Supplied profile must match an existing child's effective profile.
        profile: Option<ProfileName>,
        /// Supplied directory must match an existing child's effective directory.
        working_dir: Option<WorkingDir>,
    },
}

/// Result of checking and committing a Session owner's transaction.
pub enum CommitOutcome {
    /// The facts committed, with the inputs handed to other Sessions.
    Committed,
    /// No changes were written; the owning actor must record the tool's failure instead.
    Rejected(CommitRejection),
}

impl CommitOutcome {
    /// Fail when the commit was rejected, which only one that a tool asked for may be.
    pub(crate) fn committed(self) -> Result<(), StoreError> {
        match self {
            Self::Committed => Ok(()),
            Self::Rejected(reason) => Err(StoreError::backend(format!(
                "non-tool commit rejected: {reason}"
            ))),
        }
    }
}

/// A normal tool precondition failure, distinct from a storage failure.
#[derive(Debug, thiserror::Error)]
pub enum CommitRejection {
    /// The sending Session has an unconsumed halt.
    #[error("this Session has been halted; no message was sent")]
    Halted,
    /// The recipient no longer accepts inputs.
    #[error("session `{0}` is archived and accepts no more messages")]
    Archived(SessionName),
    /// The child already exists, with this profile rather than the supplied one.
    #[error("child Session already exists, with profile `{0}`; omit `profile` to send to it")]
    ExistsWithProfile(ProfileName),
    /// The child already exists, with this working directory rather than the supplied one.
    #[error(
        "child Session already exists, with working directory `{}`; omit `working_dir` to send to it",
        .0.path_str()
    )]
    ExistsWithWorkingDir(WorkingDir),
    /// The running configuration has no profile by this name for a new child.
    #[error("unknown profile `{0}`; create the child with one of the configured profiles")]
    ProfileUnknown(ProfileName),
}
