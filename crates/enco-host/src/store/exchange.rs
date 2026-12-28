//! What this node and the other members of the Space say to one another over the link.
//!
//! `Exchange` is its one owner in the store: it holds the link, sends this node's requests and
//! answers theirs. Who the members are, it has from what the store publishes. The replica takes the
//! log in the order it arrived, and no other request waits for it; content counts only once it
//! matches its address. It is the same on every member: what a member asks about this node or about
//! Sessions goes to whoever takes such questions here.
mod content;
mod inbound;
mod members;
mod taker;
#[cfg(test)]
mod tests;
mod wire;

use super::{KnownNodes, StoreError, consensus::Published, content::Contents};
use crate::link::{Link, LinkState, RelayState, Unreached, Unserved};
pub(super) use content::ObtainError;
use enco_core::{Member, NodeId};
use inbound::Inbound;
pub(super) use members::ASK_AGAIN_PAUSE;
use std::{collections::BTreeMap, future::Future, sync::Arc, time::Duration};
pub(super) use taker::Taker;
pub(crate) use taker::{Questions, encoded};
use tokio::{sync::mpsc, task::JoinSet};
use tokio_util::sync::CancellationToken;
#[cfg(test)]
pub(super) use wire::encode_get_answer;
pub(super) use wire::{BODY_MAX_BYTES, GetAnswer};

/// The one owner in the store of what this node says to the other members and how it answers
/// what they ask.
pub(super) struct Exchange {
    link: Arc<dyn Link>,
    this_node: NodeId,
    published: Published,
    contents: Arc<Contents>,
    /// Who gives the members this node's report.
    reports: Taker<()>,
    /// Who answers the members' questions about Sessions, each as its body.
    sessions: Taker<Vec<u8>>,
}

/// The running tasks started by [`Exchange::serve`]: those that answer the other members, and the
/// one that hears that this node was removed.
///
/// Dropping this handle cancels answering and aborts its tasks; [`Serving::stop`] waits until
/// every answer has ended and reports any panic among them.
#[must_use]
pub(super) struct Serving {
    stop: CancellationToken,
    tasks: tokio::sync::Mutex<JoinSet<()>>,
}

impl Serving {
    /// Stop answering, and wait until every answer has ended; answers still being given are
    /// given up.
    ///
    /// Fails when an answer or the reading of requests had panicked, after the same wait.
    pub(super) async fn stop(&self) -> Result<(), StoreError> {
        self.stop.cancel();
        let mut tasks = self.tasks.lock().await;
        let mut panicked = None;
        while let Some(ended) = tasks.join_next().await {
            panicked = panicked.or(ended.err());
        }
        panicked.map_or(Ok(()), |panicked| Err(StoreError::backend(panicked)))
    }
}

impl Drop for Serving {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

impl Exchange {
    /// The exchange of `this_node` with the other members `published` tells of, over `link`.
    ///
    /// Content is read from `contents`, and what is fetched is stored there.
    pub(super) fn new(
        link: Arc<dyn Link>,
        this_node: NodeId,
        published: Published,
        contents: Arc<Contents>,
    ) -> Arc<Self> {
        Arc::new(Self {
            link,
            this_node,
            published,
            contents,
            reports: Taker::default(),
            sessions: Taker::default(),
        })
    }

    /// Answer what the other members ask this node from now on, until [`Serving::stop`] or until
    /// the link takes no more.
    ///
    /// Log appends go to `on_append` one at a time, in the order they arrived. Every other question
    /// to the replica goes to `on_question`; puts and gets of content, and requests for the newest
    /// records this node has seen of the Space's nodes, are answered here. Each of these is
    /// answered on its own, so that none waits for another. What is left goes to whoever takes its
    /// kind. A request that does not decode, or that its handler answers with none, goes
    /// unanswered: its sender finds no answer. An answer that panics loses only itself, and
    /// [`Serving::stop`] reports the first such panic.
    ///
    /// `on_removed` runs once a member says that this node was removed from the Space.
    pub(super) fn serve<A, Q, FA, FQ>(
        self: &Arc<Self>,
        on_append: A,
        on_question: Q,
        on_removed: impl Future<Output = ()> + Send + 'static,
    ) -> Serving
    where
        A: Fn(Vec<u8>) -> FA + Send + Sync + 'static,
        Q: Fn(Vec<u8>) -> FQ + Send + Sync + 'static,
        FA: Future<Output = Option<Vec<u8>>> + Send + 'static,
        FQ: Future<Output = Option<Vec<u8>>> + Send + 'static,
    {
        let (appends, queued) = mpsc::unbounded_channel();
        let inbound = Inbound {
            exchange: Arc::clone(self),
            appends,
            on_question,
        };
        let stop = CancellationToken::new();
        let mut tasks = JoinSet::new();
        tasks.spawn(inbound::append_in_order(queued, on_append, stop.clone()));
        tasks.spawn(inbound.read(stop.clone()));
        tasks.spawn({
            let (link, stop) = (Arc::clone(&self.link), stop.clone());
            async move {
                if stop.run_until_cancelled(link.removed()).await.is_some() {
                    on_removed.await;
                }
            }
        });
        Serving {
            stop,
            tasks: tokio::sync::Mutex::new(tasks),
        }
    }

    /// Have `member`'s replica take the log append `body`, and its answer.
    ///
    /// Fails as [`Link::request`] does: with [`Unreached::Apart`] when nothing was sent.
    pub(super) async fn append(&self, member: NodeId, body: &[u8]) -> Result<Vec<u8>, Unreached> {
        self.link.request(member, wire::encode_append(body)).await
    }

    /// The answer of `member`'s replica to the question `body`.
    ///
    /// Fails as [`Link::request`] does: with [`Unreached::Apart`] when nothing was sent.
    pub(super) async fn ask_replica(
        &self,
        member: NodeId,
        body: &[u8],
    ) -> Result<Vec<u8>, Unreached> {
        self.link.request(member, wire::encode_replica(body)).await
    }

    /// How this node's link stands with each other member it knows right now.
    pub(super) fn links(&self) -> BTreeMap<NodeId, LinkState> {
        self.link.states()
    }

    /// How this node stands with the relay each member's record declares.
    pub(super) fn relays(&self) -> BTreeMap<NodeId, RelayState> {
        self.link.relays()
    }

    /// What `own`, this node's record, declares that this node does not serve now.
    pub(super) fn unserved(&self, own: &Member) -> Unserved {
        self.link.unserved(own)
    }

    /// The members' requests for this node's report, for whoever gives it from now on.
    pub(super) fn report_questions(&self) -> Questions<()> {
        self.reports.questions()
    }

    /// The members' questions about Sessions, each as its body, for whoever answers them from now
    /// on.
    pub(super) fn session_questions(&self) -> Questions<Vec<u8>> {
        self.sessions.questions()
    }

    /// The answer of `member` to the question about Sessions `body`; none when no one there takes
    /// such questions now, so that nothing was done about it.
    pub(super) async fn ask_about_sessions(
        &self,
        member: NodeId,
        body: &[u8],
    ) -> Result<Option<Vec<u8>>, Unreached> {
        let request = wire::encode_sessions(body);
        let answer = self.link.request(member, request).await?;
        Ok(taker::taken(answer))
    }

    /// Sample how the link stands with each other member, and ask every member the sample holds
    /// as connected for its report, all at once, each for at most `wait`.
    ///
    /// Each asked member has an entry: the bytes it answered, or none when it gave none in time.
    /// Whoever asked reads them.
    pub(super) async fn ask_reports(
        &self,
        wait: Duration,
    ) -> (
        BTreeMap<NodeId, LinkState>,
        BTreeMap<NodeId, Option<Vec<u8>>>,
    ) {
        let links = self.link.states();
        let answers = self.ask_each(&links, wire::encode_report(), wait).await;
        let reports = answers.map(|(node, answer)| (node, answer.and_then(taker::taken)));
        let reports = reports.collect();
        (links, reports)
    }

    /// The newest records that each member this node is connected with has seen of the Space's
    /// nodes.
    ///
    /// They are asked all at once. One that gives none within `wait`, or none this node reads, is
    /// left out.
    pub(super) async fn ask_newest_nodes(&self, wait: Duration) -> Vec<KnownNodes> {
        let links = self.link.states();
        let answers = self.ask_each(&links, wire::encode_nodes(), wait).await;
        let read = |(member, answer): (NodeId, Option<Vec<u8>>)| {
            let nodes = serde_json::from_slice(&answer?);
            nodes
                .inspect_err(|error| {
                    tracing::error!(%error, %member, "the records a member gave are not ones this node reads");
                })
                .ok()
        };
        answers.filter_map(read).collect()
    }

    /// What each member that `links` have as connected answers to `request`, all asked at once,
    /// each for at most `wait`; none for one that gives no answer in time.
    async fn ask_each(
        &self,
        links: &BTreeMap<NodeId, LinkState>,
        request: Vec<u8>,
        wait: Duration,
    ) -> impl Iterator<Item = (NodeId, Option<Vec<u8>>)> + use<> {
        let connected = links
            .iter()
            .filter(|(_, state)| **state == LinkState::Connected);
        let asked = connected.map(|(&node, _)| {
            let answer = self.link.request(node, request.clone());
            async move {
                let answer = tokio::time::timeout(wait, answer).await;
                (node, answer.ok().and_then(Result::ok))
            }
        });
        futures_util::future::join_all(asked).await.into_iter()
    }
}

/// The failure of a request whose answer this node does not read.
pub(super) fn unread(request: &str) -> Unreached {
    Unreached::Unanswered {
        reason: format!("the answer to a {request} is not one this node reads"),
    }
}
