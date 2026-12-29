//! What this node and the other full nodes say to one another about Sessions.
//!
//! They ask what follows their copies of trees and of channel connections, hand over inputs, have
//! each other run calls and cancel Runs, and ask one that holds a channel account to let go of it.
//!
//! `SessionExchange` takes the questions about Sessions from the store's [`Exchange`], which knows
//! nothing of them. What the store knows it answers itself; a question about more than that goes to
//! the host, which writes the answer.
mod calls;
mod connections;
mod hold;
mod inputs;
mod release;
mod telling;
#[cfg(test)]
mod tests;
mod trees;
mod wire;

use super::{
    FullNodeStore,
    exchange::{Exchange, Questions, Taker, unread},
};
use crate::{
    following::Following,
    link::{Incoming, Unreached},
};
pub(super) use connections::{BroughtInput, CommitWithInput, ConnectionNext};
use enco_core::{ChannelAccount, NodeId, SessionId};
use enco_kernel::RemoteCall;
pub(crate) use hold::{HoldQuestion, TreeProfiles};
pub(super) use inputs::{InputAnswer, InputsAnswer};
use serde::de::DeserializeOwned;
use std::{future::Future, sync::Arc};
pub(super) use telling::{NextQuestion, Telling, ToldNext};
use tokio_util::sync::CancellationToken;
pub(super) use trees::{Next, TreeNext, TreeProgress};
use wire::Kind;

/// The one owner in the store of what this node asks the other full nodes about Sessions, and of
/// how it answers what they ask.
pub(super) struct SessionExchange {
    exchange: Arc<Exchange>,
    /// What this node tells the others of what it has, and how far their copies have come.
    pub(super) telling: Telling,
    /// Who answers what takes more than the store knows: the host.
    host: Taker<HostQuestion>,
    /// Who lets go of a channel account that another node asks for.
    channels: Taker<ChannelAccount>,
}

/// A question about Sessions that the host of a node answers.
#[derive(Debug)]
pub(crate) enum HostQuestion {
    /// Whether the node can hold a tree; the answer is what stands in the way, if anything.
    Hold(HoldQuestion),
    /// To introduce itself; the answer is an [`Introduction`](enco_core::Introduction).
    Introduction,
    /// To run a call; the answer is what the call came to, or why it did not run.
    Call(RemoteCall),
    /// To cancel the Run of this Session, which the node holds; the answer is a
    /// [`CancelAnswer`](enco_kernel::CancelAnswer).
    Cancel(SessionId),
}

impl SessionExchange {
    /// What this node says over `exchange` about Sessions.
    ///
    /// What the other nodes ask of its copies is answered by `telling`, which also takes the inputs
    /// they hand over.
    pub(super) fn new(exchange: Arc<Exchange>, telling: Telling) -> Arc<Self> {
        Arc::new(Self {
            exchange,
            telling,
            host: Taker::default(),
            channels: Taker::default(),
        })
    }

    /// Answer what the other nodes ask about Sessions, until shutdown.
    ///
    /// An answer still being given is given up then. A question that does not decode, or that no
    /// answer can be given to, is let go of: whoever asked finds no answer.
    pub(super) fn answer_questions(self: Arc<Self>) -> Following {
        let questions = self.exchange.session_questions();
        questions.answer_each(move |body, incoming, stop| {
            let this = Arc::clone(&self);
            async move { this.answer(&body, incoming, &stop).await }
        })
    }

    /// Answer the question `body` that `incoming` asks until `stop`, or hand it to the host.
    async fn answer(&self, body: &[u8], incoming: Incoming, stop: &CancellationToken) {
        let (kind, body) = match wire::decode(body) {
            Ok(question) => question,
            Err(error) => {
                tracing::error!(%error, "a question from another member is not one this node reads");
                return;
            }
        };
        let member = incoming.from();
        match kind {
            Kind::Next => {
                while_awaited(incoming, stop, self.telling.answer(member, body)).await;
            }
            Kind::Inputs => while_awaited(incoming, stop, self.answer_inputs(member, body)).await,
            Kind::Hold => {
                if let Some(question) = read(body) {
                    self.host.hand(HostQuestion::Hold(question), incoming);
                }
            }
            Kind::Introduction => self.host.hand(HostQuestion::Introduction, incoming),
            Kind::Call => {
                if let Some(call) = read(body) {
                    self.host.hand(HostQuestion::Call(call), incoming);
                }
            }
            Kind::Cancel => {
                if let Some(session) = read(body) {
                    self.host.hand(HostQuestion::Cancel(session), incoming);
                }
            }
            Kind::Release => {
                if let Some(account) = read(body) {
                    self.channels.hand(account, incoming);
                }
            }
        }
    }

    /// The answer of `member` to the question of `kind` that carries `body`; none when no one there
    /// takes it now, so that nothing was done about it.
    async fn ask_if_taken(
        &self,
        member: NodeId,
        kind: Kind,
        body: &str,
    ) -> Result<Option<Vec<u8>>, Unreached> {
        let question = wire::encode(kind, body.as_bytes());
        self.exchange.ask_about_sessions(member, &question).await
    }

    /// As [`Self::ask_if_taken`], where a question that no one there takes counts as one that no
    /// answer came to.
    async fn ask(&self, member: NodeId, kind: Kind, body: &str) -> Result<Vec<u8>, Unreached> {
        let answer = self.ask_if_taken(member, kind, body).await?;
        answer.ok_or_else(|| Unreached::Unanswered {
            reason: "no one there takes such a question now".into(),
        })
    }
}

impl FullNodeStore {
    /// The members' questions about Sessions to this node's host, for whoever answers them from now
    /// on.
    ///
    /// A question that arrives while no one takes them is turned away. One that is taken and not
    /// answered is let go of: whoever asked finds no answer.
    pub(crate) fn host_questions(&self) -> Questions<HostQuestion> {
        self.sessions.host.questions()
    }
}

/// What a question comes to when `error` keeps this node from asking it, or from having or reading
/// the answer: no answer.
fn unanswered(error: impl std::fmt::Display) -> Unreached {
    Unreached::Unanswered {
        reason: error.to_string(),
    }
}

/// What a member asks the host in `body`; none when this node does not read it.
fn read<T: DeserializeOwned>(body: &[u8]) -> Option<T> {
    let unread = |error: &_| {
        tracing::error!(%error, "a question from another member is not one this node reads");
    };
    serde_json::from_slice(body).inspect_err(unread).ok()
}

/// Give `incoming` the answer `answering` comes to, which may be long in coming.
///
/// None leaves it unanswered. At `stop`, and once the member no longer waits for it, it is let go
/// of.
async fn while_awaited(
    mut incoming: Incoming,
    stop: &CancellationToken,
    answering: impl Future<Output = Option<Vec<u8>>>,
) {
    let answered = tokio::select! {
        answered = answering => answered,
        () = incoming.given_up() => None,
        () = stop.cancelled() => None,
    };
    if let Some(bytes) = answered {
        incoming.answer(bytes);
    }
}
