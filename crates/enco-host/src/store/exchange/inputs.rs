//! Inputs between the members: a node that accepted some for a tree another node holds hands them
//! over at once, and the holder says what became of each.
//!
//! The holder accepts them in one transaction, so a halt among them stops what came before it from
//! ever being started. The inputs are JSON documents one after another, and the answer is one; the
//! format is part of what a Space version covers.
use super::{BODY_MAX_BYTES, Exchange, ObtainError, unread, wire};
use crate::{link::Unreached, store::encode};
use enco_core::{Event, NodeId};
use enco_kernel::{Accepted, StoreError};
use serde::{Deserialize, Serialize};

/// What a node answers when it is handed inputs.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(in crate::store) enum InputsAnswer {
    /// What became of each, in the order they were handed over.
    Each(Vec<InputAnswer>),
    /// The node could take none of them now, for this reason; handed over again, it may.
    NotNow(String),
}

/// What became of an input at the node it was handed to.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(in crate::store) enum InputAnswer {
    /// The node has it: it waits in the Inbox there, or a Log records that it was consumed.
    Taken,
    /// The node takes it neither now nor later: its Session is archived, or the schedule it names
    /// is active no more.
    Refused,
}

impl From<Accepted> for InputAnswer {
    fn from(accepted: Accepted) -> Self {
        match accepted {
            Accepted::New | Accepted::Duplicate => Self::Taken,
            Accepted::Archived | Accepted::Inactive => Self::Refused,
        }
    }
}

impl Exchange {
    /// Hand `inputs` to `member`, which holds the tree of their Sessions; what the member says became
    /// of them.
    ///
    /// Those a message has no room for are left out, and the answer then speaks of the first ones
    /// alone. An answer this node does not read counts as no answer.
    pub(in crate::store) async fn hand_over(
        &self,
        member: NodeId,
        inputs: &[Event],
    ) -> Result<InputsAnswer, Unreached> {
        let (body, handed) = body(inputs).map_err(|error| Unreached::Unanswered {
            reason: error.to_string(),
        })?;
        let request = wire::encode_inputs(body.as_bytes());
        let answer = self.link.request(member, request).await?;
        match serde_json::from_slice(&answer) {
            Ok(InputsAnswer::Each(answers)) if answers.len() != handed => Err(unread("hand-over")),
            answer => answer.map_err(|_| unread("hand-over")),
        }
    }

    /// The answer to the inputs `body` that `member` hands over; none when this node cannot read
    /// them, or lost the member before it had the content they name.
    pub(super) async fn answer_inputs(&self, member: NodeId, body: &[u8]) -> Option<Vec<u8>> {
        let unread = |error: &serde_json::Error| {
            tracing::error!(%error, %member, "inputs a member handed over are not ones this node reads");
        };
        let inputs = serde_json::Deserializer::from_slice(body).into_iter();
        let inputs = inputs.collect::<Result<_, _>>().inspect_err(unread).ok()?;
        let answer = match self.take(member, inputs).await {
            Ok(accepted) => InputsAnswer::Each(accepted.into_iter().map(Into::into).collect()),
            Err(ObtainError::Unreached(_)) => return None,
            Err(error) => InputsAnswer::NotNow(error.to_string()),
        };
        serde_json::to_vec(&answer).inspect_err(unread).ok()
    }

    /// Accept `inputs`, once this node holds the content they name as far as `member` does.
    async fn take(&self, member: NodeId, inputs: Vec<Event>) -> Result<Vec<Accepted>, ObtainError> {
        let named = inputs.iter().flat_map(Event::blobs);
        self.obtain(member, named).await?;
        Ok(self.trees.accept(inputs).await?)
    }
}

/// The first of `inputs` as the body of a request, as many as it takes but at least one, and how
/// many those are.
fn body(inputs: &[Event]) -> Result<(String, usize), StoreError> {
    let mut body = String::new();
    for (handed, input) in inputs.iter().enumerate() {
        let input = encode(input)?;
        if handed > 0 && body.len() + input.len() > BODY_MAX_BYTES {
            return Ok((body, handed));
        }
        body.push_str(&input);
    }
    Ok((body, inputs.len()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use enco_core::{EventBody, EventId, EventSource, SessionId, Utc};

    /// Inputs a message has no room for wait for the next, and one too long for any goes alone, so it
    /// is the only one its failure holds up.
    #[test]
    fn a_hand_over_takes_the_first_inputs_that_fit_a_message() {
        let third = BODY_MAX_BYTES / 3;
        let inputs = [third, third, third, 2 * BODY_MAX_BYTES, 1].map(|bytes| Event {
            id: EventId::new(),
            session: SessionId::new(),
            source: EventSource::Cli,
            body: EventBody::UserMessage {
                text: "a".repeat(bytes),
                attachments: vec![],
                unviewable: vec![],
                earlier: vec![],
                quote: None,
            },
            received_at: Utc::now(),
        });
        let mut left = &inputs[..];
        let mut handed_over = Vec::new();
        while !left.is_empty() {
            let (body, handed) = body(left).unwrap();
            assert!(body.len() <= BODY_MAX_BYTES || handed == 1);
            let handed_inputs = serde_json::Deserializer::from_slice(body.as_bytes());
            let read: Vec<Event> = handed_inputs.into_iter().collect::<Result<_, _>>().unwrap();
            assert_eq!(read, left[..handed]);
            handed_over.push(handed);
            left = &left[handed..];
        }
        assert_eq!(handed_over, [2, 1, 1, 1]);
    }
}
