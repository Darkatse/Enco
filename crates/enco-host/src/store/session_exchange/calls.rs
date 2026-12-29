//! What a member is asked to do from afar: introduce itself, run a call, and cancel the Run of a
//! Session it holds.
//!
//! It answers a call with what the call came to, or with why it ran nothing.
//! An outcome names by address what is long: the text, the images and the file, which may be longer
//! than a message. The node that asked takes them from the one that ran the call before it goes by
//! the outcome. A call and its answer are JSON; the format is part of what a Space version covers.
use super::{Kind, SessionExchange, unanswered, unread};
use crate::{
    link::Unreached,
    store::{FullNodeStore, encode, exchange::ObtainError},
};
use async_trait::async_trait;
use enco_core::{Introduction, NodeId, SessionId, StoredOutcome};
use enco_kernel::{
    CancelAnswer, IntroductionError, Refusal, RemoteCall, RemoteCallError, RemoteNodes, StoreError,
};
use std::time::Duration;

/// How long a member has to say whether it cancelled a Run, for which the owner waits.
///
/// Cancelling only signals the Run, so an answer comes at once, unless the member just went away and
/// the link has yet to find that out.
const CANCEL_ANSWER_WAIT: Duration = Duration::from_secs(5);

/// What a node answers when it is sent a call it takes.
pub(super) type CallAnswer = Result<StoredOutcome, Refusal>;

#[async_trait]
impl RemoteNodes for FullNodeStore {
    async fn introduction(&self, node: NodeId) -> Result<Introduction, IntroductionError> {
        self.sessions
            .introduction(node)
            .await
            .map_err(|unreached| match unreached {
                Unreached::Apart(_) => IntroductionError::NotConnected,
                Unreached::Unanswered { reason } => {
                    tracing::warn!(%node, %reason, "a node did not introduce itself");
                    IntroductionError::NoAnswer
                }
            })
    }

    async fn call(
        &self,
        node: NodeId,
        call: &RemoteCall,
    ) -> Result<Result<StoredOutcome, RemoteCallError>, StoreError> {
        self.sessions.call(node, call).await
    }

    async fn cancel(&self, node: NodeId, session: SessionId) -> Option<CancelAnswer> {
        let answer = self.sessions.cancel(node, session).await;
        answer
            .inspect_err(|unreached| {
                tracing::warn!(%node, %session, %unreached, "whether a Run was cancelled is not known");
            })
            .ok()
    }
}

impl SessionExchange {
    /// What `member` says of itself when it is asked to introduce itself.
    async fn introduction(&self, member: NodeId) -> Result<Introduction, Unreached> {
        let answer = self.ask(member, Kind::Introduction, "").await?;
        serde_json::from_slice(&answer).map_err(|_| unread("request to introduce itself"))
    }

    /// Have `member` cancel the Run of `session`, which it holds.
    async fn cancel(&self, member: NodeId, session: SessionId) -> Result<CancelAnswer, Unreached> {
        let question = encode(&session).map_err(unanswered)?;
        let asked = self.ask(member, Kind::Cancel, &question);
        let answer = tokio::time::timeout(CANCEL_ANSWER_WAIT, asked);
        let answer = answer.await.map_err(unanswered)??;
        serde_json::from_slice(&answer).map_err(|_| unread("request to cancel a Run"))
    }

    /// Have `member` run `call`, and what it came to, with all that the outcome names held here.
    ///
    /// An outcome whose content does not all arrive counts as no answer, and so does an answer this
    /// node does not read.
    pub(super) async fn call(
        &self,
        member: NodeId,
        call: &RemoteCall,
    ) -> Result<Result<StoredOutcome, RemoteCallError>, StoreError> {
        let no_answer = |reason: &dyn std::fmt::Display| {
            tracing::warn!(%member, call = %call.call, %reason, "no outcome of a call came");
            Ok(Err(RemoteCallError::NoAnswer))
        };
        let answer = match self.ask_if_taken(member, Kind::Call, &encode(call)?).await {
            Ok(Some(answer)) => answer,
            // No one there took it, so it did not run.
            Ok(None) => return Ok(Err(RemoteCallError::Refused(Refusal::NotServing))),
            Err(Unreached::Apart(_)) => return Ok(Err(RemoteCallError::NotConnected)),
            Err(Unreached::Unanswered { reason }) => return no_answer(&reason),
        };
        let outcome = match serde_json::from_slice::<CallAnswer>(&answer) {
            Ok(Ok(outcome)) => outcome,
            Ok(Err(refusal)) => return Ok(Err(RemoteCallError::Refused(refusal))),
            Err(error) => return no_answer(&error),
        };
        for hash in outcome.blobs() {
            match self.exchange.obtain_one(member, hash).await {
                Ok(true) => {}
                Ok(false) => return no_answer(&format!("it did not give content {hash}")),
                Err(ObtainError::Store(error)) => return Err(error),
                Err(error) => return no_answer(&error),
            }
        }
        Ok(Ok(outcome))
    }
}
