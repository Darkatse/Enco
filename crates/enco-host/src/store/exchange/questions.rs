//! What a member asks that the store alone cannot answer: its questions go to the host, and this
//! node's own go to the members' hosts.
use super::{Exchange, unread, wire};
use crate::{
    link::{Incoming, LinkState, Unreached},
    store::{SqliteStore, encode},
};
use enco_core::{NodeId, ProfileName, RoamObstacle, SessionId, SessionName};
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
/// A question that arrives while no one takes them is let go of at once, so the link does not hold
/// it open for an answer that no one is giving.
#[derive(Clone, Default)]
pub(super) struct HostQuestions(Arc<Mutex<Option<mpsc::UnboundedSender<Asking>>>>);

impl HostQuestions {
    /// Take the questions that arrive from now on; whoever took them before gets no more.
    fn take(&self) -> mpsc::UnboundedReceiver<Asking> {
        let (taker, questions) = mpsc::unbounded_channel();
        *self.taker() = Some(taker);
        questions
    }

    /// Hand `question`, which `incoming` asks, to whoever takes the questions, and let go of it
    /// when no one does.
    pub(super) fn hand(&self, question: Question, incoming: Incoming) {
        if let Some(taker) = self.taker().as_ref() {
            // The question comes back when the taker is gone, and is let go of here.
            let _ = taker.send((question, incoming));
        }
    }

    fn taker(&self) -> std::sync::MutexGuard<'_, Option<mpsc::UnboundedSender<Asking>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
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
}

impl SqliteStore {
    /// Take the members' questions to this node's host from now on, in the order they arrive.
    ///
    /// Whoever took them before gets no more. A question that arrives while no one takes them, or
    /// that is never answered, is let go of: its sender finds no answer.
    pub(crate) fn questions(&self) -> mpsc::UnboundedReceiver<Asking> {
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
