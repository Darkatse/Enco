//! What a member asks that the store alone cannot answer: its questions go to the host, and this
//! node's own go to the members' hosts.
use super::{CallAnswer, Exchange, unread, wire};
use crate::{
    link::{Incoming, LinkState, Unreached},
    store::{SqliteStore, encode},
};
use enco_core::{Introduction, NodeId, ProfileName, RoamObstacle, SessionId, SessionName};
use enco_kernel::{Refusal, RemoteCall};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};
use tokio::sync::mpsc;

/// A question to the host of a node.
#[derive(Debug)]
pub(crate) enum Question {
    /// What the node says of itself; the answer is the host's own.
    Report,
    /// Whether the node can hold a tree; the answer is what stands in the way, if anything.
    Hold(HoldQuestion),
    /// To introduce itself; the answer is an [`Introduction`].
    Introduction,
    /// To run a call; the answer is a [`CallAnswer`].
    Call(RemoteCall),
}

/// The question whether a node can hold a tree that another holds.
///
/// Its format, and that of the answer, is JSON and part of what a Space version covers.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct HoldQuestion {
    /// The tree, by its root.
    pub(crate) root: SessionId,
    /// The profiles the tree uses, each of which the node must have a reply model for.
    pub(crate) profiles: TreeProfiles,
}

/// How the node that is asked whether it can hold a tree learns which profiles the tree uses.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum TreeProfiles {
    /// The node that asks says them, each with one of the Sessions that use it.
    ///
    /// It holds the tree, and the copy of the other may not have come as far.
    Told(BTreeMap<ProfileName, SessionName>),
    /// The node that is asked looks them up in its own store: its copy is complete.
    ///
    /// Only that node knows of the commands for the tree that it accepted and that have not reached
    /// the holder.
    LookUp,
}

/// A question with the request that asks it, which takes the answer.
pub(crate) type Asking = (Question, Incoming);

/// Where the members' questions to the host go: to the host, while it takes them.
///
/// One that arrives while no one takes them is turned away.
#[derive(Clone, Default)]
pub(super) struct HostQuestions(Arc<Mutex<Option<mpsc::UnboundedSender<Asking>>>>);

impl HostQuestions {
    /// Take the questions that arrive from now on; whoever took them before gets no more.
    pub(super) fn take(&self) -> Questions {
        let (taker, questions) = mpsc::unbounded_channel();
        *self.taker() = Some(taker);
        Questions(questions)
    }

    /// Hand `question`, which `incoming` asks, to whoever takes the questions.
    pub(super) fn hand(&self, question: Question, incoming: Incoming) {
        let asking = (question, incoming);
        let untaken = match self.taker().as_ref() {
            // The question comes back when the taker is gone.
            Some(taker) => taker.send(asking).err().map(|unsent| unsent.0),
            None => Some(asking),
        };
        if let Some(asking) = untaken {
            turn_away(asking);
        }
    }

    fn taker(&self) -> std::sync::MutexGuard<'_, Option<mpsc::UnboundedSender<Asking>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The members' questions to this node's host, in the order they arrive, for whoever answers them.
#[derive(Debug)]
pub(crate) struct Questions(mpsc::UnboundedReceiver<Asking>);

impl Questions {
    /// Wait for the next question; none once someone else takes them.
    pub(crate) async fn next(&mut self) -> Option<Asking> {
        self.0.recv().await
    }

    /// Take no more questions, and turn away those that arrived and were not taken.
    pub(crate) async fn close(mut self) {
        self.0.close();
        while let Some(asking) = self.0.recv().await {
            turn_away(asking);
        }
    }
}

/// Let go of a question that no one takes, so the link does not hold it open for an answer that no
/// one is giving.
///
/// A call is refused instead: let go of, it would pass for one that may have run.
fn turn_away((question, incoming): Asking) {
    if let Question::Call(_) = question {
        incoming.answer(encoded(&CallAnswer::Err(Refusal::NotServing)));
    }
}

/// `answer` to a question to a host, as the bytes the link carries.
#[expect(
    clippy::expect_used,
    reason = "an answer holds JSON values, strings, numbers and sequences with string keys, which JSON always represents"
)]
pub(crate) fn encoded(answer: &impl Serialize) -> Vec<u8> {
    serde_json::to_vec(answer).expect("an answer serializes")
}

impl Exchange {
    /// Sample how the link stands with each other member, and ask every member the sample holds
    /// as connected for its report, all at once, each for at most `wait`.
    ///
    /// Each asked member has an entry: the bytes it answered, or none when it gave none in time.
    /// Whoever asked reads them.
    async fn ask_reports(
        &self,
        wait: Duration,
    ) -> (
        BTreeMap<NodeId, LinkState>,
        BTreeMap<NodeId, Option<Vec<u8>>>,
    ) {
        let links = self.link.states();
        let connected = links
            .iter()
            .filter(|(_, state)| **state == LinkState::Connected);
        let asked = connected.map(|(&node, _)| async move {
            let answered =
                tokio::time::timeout(wait, self.link.request(node, wire::encode_report())).await;
            let bytes = match answered {
                Ok(Ok(answer)) => Some(answer),
                _ => None,
            };
            (node, bytes)
        });
        let reports = futures_util::future::join_all(asked).await;
        (links, reports.into_iter().collect())
    }

    /// What keeps `member` from holding the tree of `question`, as its host says; none when nothing
    /// does.
    pub(in crate::store) async fn ask_if_it_can_hold(
        &self,
        member: NodeId,
        question: &HoldQuestion,
    ) -> Result<Option<RoamObstacle>, Unreached> {
        let question = encode(question).map_err(|error| Unreached::Unanswered {
            reason: error.to_string(),
        })?;
        let request = wire::encode_hold(question.as_bytes());
        let answer = self.link.request(member, request).await?;
        serde_json::from_slice(&answer).map_err(|_| unread("question whether it can hold a tree"))
    }

    /// What `member` says of itself when it is asked to introduce itself.
    pub(super) async fn introduction(&self, member: NodeId) -> Result<Introduction, Unreached> {
        let request = wire::encode_introduction();
        let answer = self.link.request(member, request).await?;
        serde_json::from_slice(&answer).map_err(|_| unread("request to introduce itself"))
    }
}

impl SqliteStore {
    /// Take the members' questions to this node's host from now on, in the order they arrive.
    ///
    /// Whoever took them before gets no more. A question that arrives while no one takes them, or
    /// that is never answered, is let go of: its sender finds no answer. A call that arrives while
    /// no one takes them is refused.
    pub(crate) fn questions(&self) -> Questions {
        self.exchange.questions.take()
    }

    /// Sample how this node's link stands with each other member, and ask every member the
    /// sample holds as connected for its report, each for at most `wait`.
    ///
    /// Each asked member has an entry: the bytes it answered, or none when it gave none in time.
    pub(crate) async fn ask_reports(
        &self,
        wait: Duration,
    ) -> (
        BTreeMap<NodeId, LinkState>,
        BTreeMap<NodeId, Option<Vec<u8>>>,
    ) {
        self.exchange.ask_reports(wait).await
    }
}
