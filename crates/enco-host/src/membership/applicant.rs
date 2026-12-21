//! A node that asks to join with a ticket, as the link hands it to the host.
use super::TicketSecret;
use crate::{
    secrets::ResealError,
    store::{JoinRefused, TicketRefused},
};
use enco_core::{ContentHash, Member};
use enco_kernel::{StoreError, SubmitError};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio::sync::oneshot;

/// What the node is answered with: the Space's members, or why it cannot join.
pub type Answer = Result<Arc<[Member]>, Refusal>;

/// A node that asks to join the Space, presenting a ticket.
///
/// The link gives one only once the node proved, on the connection it dialed, that it holds
/// the identity key and the endpoint key its record names. What the host is given of the
/// ticket is the hash of its secret: the presented secret itself never passes through here.
#[derive(Debug)]
pub struct Applicant {
    /// The hash of the secret the node presented.
    pub(crate) ticket: ContentHash,
    /// The node's record, as it asks the Space to hold it.
    pub(crate) member: Member,
    answer: oneshot::Sender<Answer>,
}

impl Applicant {
    /// The applicant whose record is `member` and who presented `secret`, and where its answer
    /// appears.
    pub fn new(secret: &TicketSecret, member: Member) -> (Self, oneshot::Receiver<Answer>) {
        let (answer, answered) = oneshot::channel();
        (
            Self {
                ticket: secret.hash(),
                member,
                answer,
            },
            answered,
        )
    }

    /// The node's record.
    pub fn member(&self) -> &Member {
        &self.member
    }

    /// Answer the node with `answer`.
    pub fn answer(self, answer: Answer) {
        // The node has gone when its end is gone; there is no one to tell.
        let _ = self.answer.send(answer);
    }
}

/// Why the node could not join, as it is told.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
    /// The ticket was not usable.
    #[error(transparent)]
    Ticket(TicketRefused),
    /// The control plane did not let the node join.
    #[error(transparent)]
    Join(JoinRefused),
    /// The member that issued the ticket could not have the node join.
    #[error("the member that issued the ticket could not have this node join: {reason}")]
    Unable {
        /// What failed.
        reason: String,
    },
}

impl From<TicketRefused> for Refusal {
    fn from(refused: TicketRefused) -> Self {
        Self::Ticket(refused)
    }
}

impl From<JoinRefused> for Refusal {
    fn from(refused: JoinRefused) -> Self {
        Self::Join(refused)
    }
}

impl From<ResealError> for Refusal {
    fn from(error: ResealError) -> Self {
        Self::Unable {
            reason: error.to_string(),
        }
    }
}

impl From<StoreError> for Refusal {
    fn from(error: StoreError) -> Self {
        Self::Unable {
            reason: error.to_string(),
        }
    }
}

impl From<SubmitError> for Refusal {
    fn from(error: SubmitError) -> Self {
        Self::Unable {
            reason: error.to_string(),
        }
    }
}
