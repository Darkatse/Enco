//! The owner's backtrack command, submitted only when the message it replies to is in the
//! conversation's current Session.
//!
//! The message is found among the facts that recorded it: the inputs in the Log and this
//! connection's delivery settlements.
use super::*;
use enco_kernel::ConsumedMessage;

const TO_AGENT_MESSAGE: &str = "Back at that message. Later messages are no longer part of the \
    conversation; changes they made outside it were not undone.";
const TO_OWNER_MESSAGE: &str = "Back at your message; replying again.";
const TO_MEMBER_MESSAGE: &str = "Back at that message; replying again.";
const NO_REPLY: &str = "Send this as a reply to the message to go back to.";
pub(super) const NOT_RECORDED: &str = "That message is not part of any conversation.";

/// A message the owner pointed at, where the Log has it and how to acknowledge going back to it.
struct Target {
    pos: LogPos,
    receipt: &'static str,
}

impl Connection {
    /// Submit a backtrack to the message `reply` names, or refuse it; the update is accepted
    /// either way, and a receipt tells the owner which happened.
    pub(super) async fn backtrack(
        &mut self,
        mut state: State,
        key: String,
        source: EventSource,
        (conversation, kind): (&str, &transport::ConversationKind),
        reply: Option<String>,
    ) -> Result<Option<String>, ChannelError> {
        let (current, notice) = match self.addressed(&mut state, conversation, kind).await? {
            Ok(addressed) => addressed,
            Err(receipt) => return self.receipt(state, key, receipt).await,
        };
        match self.target(conversation, current, reply.as_deref()).await? {
            Ok(Target { pos, receipt }) => {
                let body = EventBody::Backtrack { to: Some(pos) };
                let submitted = self.submit(state, current, source, body, key).await?;
                Ok(conversation::commanded(submitted, notice, receipt))
            }
            Err(refusal) => {
                let receipt = conversation::with_notice(notice, &refusal);
                self.receipt(state, key, receipt).await
            }
        }
    }

    /// The message `reply` names in `conversation`, or why `current`, the Session the conversation
    /// goes to, cannot go back to it.
    async fn target(
        &self,
        conversation: &str,
        current: SessionId,
        reply: Option<&str>,
    ) -> Result<Result<Target, String>, ChannelError> {
        let Some(reply) = reply else {
            return Ok(Err(NO_REPLY.into()));
        };
        // Two Sessions may have it, and the conversation goes to one of them.
        let consumed = self
            .kernel
            .consumed_message(&self.account, conversation, reply)
            .await?
            .into_iter()
            .max_by_key(|place| place.session == current);
        let (session, pos, receipt) = match consumed {
            Some(ConsumedMessage {
                session,
                pos,
                owner: true,
            }) => (session, pos, TO_OWNER_MESSAGE),
            Some(ConsumedMessage {
                session,
                pos,
                owner: false,
            }) => (session, pos, TO_MEMBER_MESSAGE),
            None => {
                let delivered = self
                    .store
                    .delivered_message(&self.account, conversation, reply)
                    .await?;
                let Some(Delivery { session, pos, .. }) = delivered else {
                    return Ok(Err(NOT_RECORDED.into()));
                };
                (session, pos, TO_AGENT_MESSAGE)
            }
        };
        if session == current {
            return Ok(Ok(Target { pos, receipt }));
        }
        let SessionRecord {
            name, archived_at, ..
        } = self.kernel.session(session).await?;
        Ok(Err(match archived_at {
            Some(_) => format!("That message is in Session {name}, which is archived."),
            None => format!("That message is in Session {name}; switch to it first."),
        }))
    }
}
