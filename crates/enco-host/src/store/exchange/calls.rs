//! Working on another member from afar: it introduces itself, and it runs a call and answers with
//! what the call came to, or with why it ran nothing.
//!
//! An outcome names by address what is long: the text, the images and the file, which may be longer
//! than a message. The node that asked takes them from the one that ran the call before it goes by
//! the outcome. A call and its answer are JSON; the format is part of what a Space version covers.
use super::{Exchange, ObtainError, wire};
use crate::{
    link::Unreached,
    store::{SqliteStore, encode},
};
use async_trait::async_trait;
use enco_core::{Introduction, NodeId, StoredOutcome};
use enco_kernel::{
    IntroductionError, Refusal, RemoteCall, RemoteCallError, RemoteNodes, StoreError,
};

/// What a node answers when it is sent a call.
pub(super) type CallAnswer = Result<StoredOutcome, Refusal>;

#[async_trait]
impl RemoteNodes for SqliteStore {
    async fn introduction(&self, node: NodeId) -> Result<Introduction, IntroductionError> {
        self.exchange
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
        self.exchange.call(node, call).await
    }
}

impl Exchange {
    /// Have `member` run `call`, and what it came to, with all that the outcome names held here.
    ///
    /// An outcome whose content does not all arrive counts as no answer, and so does an answer this
    /// node does not read.
    pub(super) async fn call(
        &self,
        member: NodeId,
        call: &RemoteCall,
    ) -> Result<Result<StoredOutcome, RemoteCallError>, StoreError> {
        let request = wire::encode_call(encode(call)?.as_bytes());
        let no_answer = |reason: &dyn std::fmt::Display| {
            tracing::warn!(%member, call = %call.call, %reason, "no outcome of a call came");
            Ok(Err(RemoteCallError::NoAnswer))
        };
        let answer = match self.link.request(member, request).await {
            Ok(answer) => answer,
            Err(Unreached::Apart(_)) => return Ok(Err(RemoteCallError::NotConnected)),
            Err(Unreached::Unanswered { reason }) => return no_answer(&reason),
        };
        let outcome = match serde_json::from_slice::<CallAnswer>(&answer) {
            Ok(Ok(outcome)) => outcome,
            Ok(Err(refusal)) => return Ok(Err(RemoteCallError::Refused(refusal))),
            Err(error) => return no_answer(&error),
        };
        for hash in outcome.blobs() {
            match self.obtain_one(member, hash).await {
                Ok(true) => {}
                Ok(false) => return no_answer(&format!("it did not give content {hash}")),
                Err(ObtainError::Store(error)) => return Err(error),
                Err(error) => return no_answer(&error),
            }
        }
        Ok(Ok(outcome))
    }
}
