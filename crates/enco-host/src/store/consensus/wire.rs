//! What the members say to one another over the link about the control plane, and what they
//! answer.
//!
//! A request either carries log entries from the leader, or hands a command to it. Nothing asks
//! for a vote while one member votes, and no snapshot is sent while the log is never purged, so
//! neither has a form here. Each goes between members as the body of a request of its own kind;
//! the format is part of what a Space version covers.
use super::{
    Entry, LogId, TypeConfig,
    shapes::{Ballot, LogPosition, Payload},
};
use crate::store::{BackendResult, content::Content, exchange::BODY_MAX_BYTES};
use enco_kernel::StoreError;
use enco_space::Command;
use openraft::raft::{AppendEntriesRequest, AppendError, AppendResult, ConflictHint};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

/// How the leader answered a command handed to it.
///
/// Each variant says what is known to have happened to the command, mirroring the outcomes of
/// the leader's own write.
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(super) enum Submitted {
    /// The control plane decided the command; the decision reaches the sender with the log.
    Decided,
    /// This node does not hold the content the command names and took nothing: nothing
    /// happened.
    Lacking {
        /// What it lacks; the files of a source tree are listed once its manifest is held.
        content: Vec<Content>,
    },
    /// This node's replica had stopped and took nothing: nothing happened.
    Stopped {
        /// Why it stopped.
        reason: String,
    },
    /// This node's replica took the command and no decision appeared here: it may have taken
    /// effect, or may yet.
    DecisionUnknown {
        /// Why no decision appeared.
        reason: String,
    },
    /// A fault kept this node from taking the command: nothing was written.
    Failed {
        /// The fault.
        reason: String,
    },
}

/// Entries the leader sends for a member's log, with how far the member may apply.
#[derive(Serialize, Deserialize)]
pub(super) struct Append {
    /// The leader's vote.
    vote: Ballot,
    /// The entry the new ones follow; none when they start the log.
    after: Option<LogPosition>,
    entries: Vec<Sent>,
    /// The last entry the member may apply; none while the leader has committed nothing.
    committed: Option<LogPosition>,
}

/// One entry as it is sent.
#[derive(Serialize, Deserialize)]
struct Sent {
    at: LogPosition,
    payload: Payload,
}

/// How a member answered an [`Append`].
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(super) enum Appended {
    /// It holds the entries; `last` is the last entry it accepted.
    Accepted { last: Option<LogPosition> },
    /// Its log does not hold the entry at `after`.
    Conflict {
        /// The `after` of the request.
        after: LogPosition,
        /// Positions of its log after it dropped what conflicted, to guide the next request;
        /// none when it gave no such guide.
        log: Option<Vec<LogPosition>>,
    },
    /// It has cast a later vote than the sender's.
    LaterVote { vote: Ballot },
}

impl From<AppendEntriesRequest<TypeConfig>> for Append {
    fn from(request: AppendEntriesRequest<TypeConfig>) -> Self {
        let AppendEntriesRequest {
            vote,
            prev_log_id,
            entries,
            leader_commit,
        } = request;
        let sent = |entry: Entry| Sent {
            at: (&entry.log_id).into(),
            payload: (&entry.payload).into(),
        };
        Self {
            vote: (&vote).into(),
            after: prev_log_id.as_ref().map(Into::into),
            entries: entries.into_iter().map(sent).collect(),
            committed: leader_commit.as_ref().map(Into::into),
        }
    }
}

impl From<Append> for AppendEntriesRequest<TypeConfig> {
    fn from(append: Append) -> Self {
        let entry = |sent: Sent| Entry {
            log_id: sent.at.into(),
            payload: sent.payload.into(),
        };
        Self {
            vote: append.vote.into(),
            prev_log_id: append.after.map(Into::into),
            entries: append.entries.into_iter().map(entry).collect(),
            leader_commit: append.committed.map(Into::into),
        }
    }
}

impl From<AppendResult<TypeConfig>> for Appended {
    fn from(result: AppendResult<TypeConfig>) -> Self {
        let positions =
            |hint: ConflictHint<TypeConfig>| hint.log_ids.iter().map(Into::into).collect();
        match result {
            Ok(last) => Self::Accepted {
                last: last.as_ref().map(Into::into),
            },
            Err(AppendError::Conflict { log_id, hint }) => Self::Conflict {
                after: (&log_id).into(),
                log: hint.map(positions),
            },
            Err(AppendError::HigherVote(vote)) => Self::LaterVote {
                vote: (&vote).into(),
            },
        }
    }
}

impl From<Appended> for AppendResult<TypeConfig> {
    fn from(appended: Appended) -> Self {
        let hint =
            |log: Vec<LogPosition>| ConflictHint::new(log.into_iter().map(LogId::from).collect());
        match appended {
            Appended::Accepted { last } => Ok(last.map(Into::into)),
            Appended::Conflict { after, log } => Err(AppendError::Conflict {
                log_id: after.into(),
                hint: log.map(hint),
            }),
            Appended::LaterVote { vote } => Err(AppendError::HigherVote(vote.into())),
        }
    }
}

impl Append {
    /// `request` as the body of a log append, with as many of its entries from the first on as
    /// fit; the member acknowledges the last one it was sent.
    ///
    /// Fails when the first entry alone does not fit, which no command the replica took does.
    pub(super) fn fitting(
        request: AppendEntriesRequest<TypeConfig>,
    ) -> Result<Vec<u8>, StoreError> {
        let mut append = Self::from(request);
        loop {
            let bytes = encode(&append)?;
            if bytes.len() <= BODY_MAX_BYTES {
                return Ok(bytes);
            }
            if append.entries.len() <= 1 {
                return Err(StoreError::backend(format!(
                    "a log entry takes {} bytes, and a request between members carries at most \
                     {BODY_MAX_BYTES}",
                    bytes.len()
                )));
            }
            append.entries.truncate(append.entries.len() / 2);
        }
    }
}

/// The most bytes a command may take as an entry's payload, so that an append with the entry
/// alone fits in the body of a request between members.
pub(in crate::store) const COMMAND_MAX_BYTES: usize = BODY_MAX_BYTES - 64 * 1024;

/// How many bytes `command` takes as an entry's payload.
pub(super) fn payload_bytes(command: &Command) -> Result<usize, StoreError> {
    Ok(encode(command)?.len())
}

/// The payload `message` as JSON bytes.
pub(super) fn encode(message: &impl Serialize) -> Result<Vec<u8>, StoreError> {
    serde_json::to_vec(message).backend()
}

/// The message `bytes` carry; fails when they are not one.
pub(super) fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, StoreError> {
    serde_json::from_slice(bytes).backend()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::consensus::{Proposal, ReplicaId};
    use enco_core::{CommandId, NodeId};
    use enco_space::{CommandBody, Sealed};
    use openraft::{EntryPayload, type_config::alias::LeaderIdOf, vote::RaftLeaderId};

    /// A request with one entry for each of `sizes`, whose command takes about that many bytes.
    fn request(sizes: &[usize]) -> AppendEntriesRequest<TypeConfig> {
        let leader = LeaderIdOf::<TypeConfig>::new(1, ReplicaId::of(NodeId::new()));
        let entry = |(index, size): (usize, &usize)| Entry {
            log_id: LogId::new(leader.clone(), index as u64 + 1),
            payload: EntryPayload::Normal(Proposal(Command {
                id: CommandId::new(),
                body: CommandBody::SetSecret {
                    name: "token".parse().unwrap(),
                    sealed: Sealed {
                        to: Default::default(),
                        ciphertext: "x".repeat(*size),
                    },
                },
            })),
        };
        AppendEntriesRequest {
            vote: openraft::Vote::new_committed(1, ReplicaId::of(NodeId::new())),
            prev_log_id: None,
            entries: sizes.iter().enumerate().map(entry).collect(),
            leader_commit: None,
        }
    }

    /// How many entries the encoded append body carries.
    fn carried(bytes: &[u8]) -> usize {
        decode::<Append>(bytes).unwrap().entries.len()
    }

    #[test]
    fn a_request_carries_the_entries_that_fit_in_a_message_from_the_first_on() {
        assert_eq!(carried(&Append::fitting(request(&[1, 2, 3])).unwrap()), 3);
        // Two entries that do not fit together: the first goes alone.
        let over_half = BODY_MAX_BYTES / 2 + 1;
        let fitting = Append::fitting(request(&[over_half, over_half])).unwrap();
        assert!(fitting.len() <= BODY_MAX_BYTES);
        assert_eq!(carried(&fitting), 1);
        // An entry that fits in no message is not sent in part.
        assert!(Append::fitting(request(&[BODY_MAX_BYTES])).is_err());
    }
}
