//! Inputs between the members: a node that accepted some for a tree another node holds hands them
//! over at once, and the holder says what became of each.
//!
//! The holder accepts them in one transaction, so a halt among them stops what came before it from
//! ever being started. It takes none that were accepted on a copy with something it does not have:
//! what they point at there may be no part of the tree.
//!
//! The copy and the inputs are JSON documents one after another, and the answer is one; the format
//! is part of what a Space version covers.
use super::{Kind, SessionExchange, unread, wire::BODY_MAX_BYTES};
use crate::{
    link::Unreached,
    store::{encode, exchange::ObtainError, tree_commits::AcceptedOn},
};
use enco_core::{Event, NodeId};
use enco_kernel::{Accepted, StoreError};
use serde::{Deserialize, Serialize};

/// What a node answers when it is handed inputs.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(in crate::store) enum InputsAnswer {
    /// What became of each, in the order they were handed over.
    Each(Vec<InputAnswer>),
    /// The node takes none of them yet: the copy they were accepted on has something it does not.
    ///
    /// It takes them once the other node has heard where the tree goes on, and cut that.
    Unheard,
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
        if accepted.refused() {
            Self::Refused
        } else {
            Self::Taken
        }
    }
}

impl SessionExchange {
    /// Hand `inputs`, which this node accepted `on` its copy of their tree, to `member`; what the
    /// member says became of them.
    ///
    /// Those a message has no room for are left out, and the answer then speaks of the first ones
    /// alone. An answer this node does not read counts as no answer.
    pub(in crate::store) async fn hand_over(
        &self,
        member: NodeId,
        on: AcceptedOn,
        inputs: impl Iterator<Item = &Event> + Send,
    ) -> Result<InputsAnswer, Unreached> {
        let (body, handed) = body(on, inputs).map_err(|error| Unreached::Unanswered {
            reason: error.to_string(),
        })?;
        let answer = self.ask(member, Kind::Inputs, &body).await?;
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
        let (on, inputs) = read(body).inspect_err(unread).ok()?;
        let answer = match self.take(member, on, inputs).await {
            Ok(Some(accepted)) => {
                InputsAnswer::Each(accepted.into_iter().map(Into::into).collect())
            }
            Ok(None) => InputsAnswer::Unheard,
            Err(ObtainError::Unreached(_)) => return None,
            Err(error) => InputsAnswer::NotNow(error.to_string()),
        };
        serde_json::to_vec(&answer).inspect_err(unread).ok()
    }

    /// Accept `inputs`, which wait at `member`, once this node holds the content they name as far
    /// as that one does.
    ///
    /// None are taken when the copy they were accepted `on` has something this node does not.
    pub(in crate::store) async fn take(
        &self,
        member: NodeId,
        on: AcceptedOn,
        inputs: Vec<Event>,
    ) -> Result<Option<Vec<Accepted>>, ObtainError> {
        let named = inputs.iter().flat_map(Event::blobs);
        self.exchange.obtain(member, named).await?;
        Ok(self.trees.accept(member, on, inputs).await?)
    }
}

/// The body of a request that hands over the first of `inputs`, accepted `on` a copy of their tree:
/// as many as it takes but at least one, and how many those are.
fn body<'a>(
    on: AcceptedOn,
    inputs: impl Iterator<Item = &'a Event>,
) -> Result<(String, usize), StoreError> {
    let (mut body, mut handed) = (encode(&on)?, 0);
    for input in inputs {
        let input = encode(input)?;
        if handed > 0 && body.len() + input.len() > BODY_MAX_BYTES {
            break;
        }
        body.push_str(&input);
        handed += 1;
    }
    Ok((body, handed))
}

/// What the `body` of a request hands over, and the copy on which the other node accepted it.
fn read(body: &[u8]) -> serde_json::Result<(AcceptedOn, Vec<Event>)> {
    let mut documents = serde_json::Deserializer::from_slice(body);
    let on = AcceptedOn::deserialize(&mut documents)?;
    let inputs = documents.into_iter().collect::<Result<_, _>>()?;
    Ok((on, inputs))
}

#[cfg(test)]
mod tests {
    use super::*;
    use enco_core::{EventBody, EventId, EventSource, SessionId, Utc};

    /// Inputs a message has no room for wait for the next, and one too long for any goes alone, so
    /// it is the only one its failure holds up.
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
        let on = AcceptedOn {
            root: SessionId::new(),
            last: None,
        };
        let mut left = &inputs[..];
        let mut handed_over = Vec::new();
        while !left.is_empty() {
            let (body, handed) = body(on, left.iter()).unwrap();
            assert!(body.len() <= BODY_MAX_BYTES || handed == 1);
            assert_eq!(
                read(body.as_bytes()).unwrap(),
                (on, left[..handed].to_vec())
            );
            handed_over.push(handed);
            left = &left[handed..];
        }
        assert_eq!(handed_over, [2, 1, 1, 1]);
    }
}
