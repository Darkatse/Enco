//! What this node and the other members of the Space say to one another over the link.
//!
//! `Exchange` is its one owner in the store: it holds the link and the published nodes, sends this
//! node's requests and answers theirs. The replica takes the log in the order it arrived, and no
//! other request waits for it; content counts only once it matches its address. It is the same on
//! every member: what a member asks about this node or about Sessions goes to whoever takes such
//! questions here.
mod content;
mod inbound;
mod members;
mod taker;
#[cfg(test)]
mod tests;
mod wire;

use super::{KnownNodes, StoreError, content::Contents};
use crate::link::{Link, LinkState, RelayState, Unreached, Unserved};
pub(super) use content::ObtainError;
use enco_core::{Member, NodeId};
use inbound::Inbound;
pub(super) use members::ASK_AGAIN_PAUSE;
use std::{collections::BTreeMap, future::Future, sync::Arc, time::Duration};
pub(super) use taker::Taker;
pub(crate) use taker::{Questions, encoded};
use tokio::{
    sync::{mpsc, watch},
    task::JoinSet,
};
use tokio_util::sync::CancellationToken;
#[cfg(test)]
pub(super) use wire::encode_get_answer;
pub(super) use wire::{BODY_MAX_BYTES, GetAnswer};

/// The one owner in the store of what this node says to the other members and how it answers
/// what they ask.
pub(super) struct Exchange {
    link: Arc<dyn Link>,
    this_node: NodeId,
    nodes: watch::Receiver<Arc<KnownNodes>>,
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
    /// The exchange of `this_node` with the other members among `nodes` over `link`.
    ///
    /// Content is read from `contents`, and what is fetched is stored there.
    pub(super) fn new(
        link: Arc<dyn Link>,
        this_node: NodeId,
        nodes: watch::Receiver<Arc<KnownNodes>>,
        contents: Arc<Contents>,
    ) -> Arc<Self> {
        Arc::new(Self {
            link,
            this_node,
            nodes,
            contents,
            reports: Taker::default(),
            sessions: Taker::default(),
        })
    }

    /// Answer what the other members ask this node from now on, until [`Serving::stop`] or until
    /// the link takes no more.
    ///
    /// Log appends go to `on_append` one at a time, in the order they arrived. Handed commands go
    /// to `on_submit`, and puts and gets of content are answered here, each on its own, so that
    /// none waits for another. Every other question goes to whoever takes its kind. A request that
    /// does not decode, or that its handler answers with none, goes unanswered: its sender finds no
    /// answer. An answer that panics loses only itself, and [`Serving::stop`] reports the first
    /// such panic.
    ///
    /// `on_removed` runs once a member says that this node was removed from the Space.
    pub(super) fn serve<A, S, FA, FS>(
        self: &Arc<Self>,
        on_append: A,
        on_submit: S,
        on_removed: impl Future<Output = ()> + Send + 'static,
    ) -> Serving
    where
        A: Fn(Vec<u8>) -> FA + Send + Sync + 'static,
        S: Fn(Vec<u8>) -> FS + Send + Sync + 'static,
        FA: Future<Output = Option<Vec<u8>>> + Send + 'static,
        FS: Future<Output = Option<Vec<u8>>> + Send + 'static,
    {
        let (appends, queued) = mpsc::unbounded_channel();
        let inbound = Inbound {
            exchange: Arc::clone(self),
            appends,
            on_submit,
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

    /// Hand `member` the command `body`, and its answer.
    ///
    /// Fails as [`Link::request`] does: with [`Unreached::Apart`] when nothing was sent.
    pub(super) async fn submit(&self, member: NodeId, body: &[u8]) -> Result<Vec<u8>, Unreached> {
        self.link.request(member, wire::encode_submit(body)).await
    }

    /// How this node's link stands with each other member it knows right now.
    pub(super) fn states(&self) -> BTreeMap<NodeId, LinkState> {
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
        let connected = links
            .iter()
            .filter(|(_, state)| **state == LinkState::Connected);
        let asked = connected.map(|(&node, _)| async move {
            let request = self.link.request(node, wire::encode_report());
            let bytes = match tokio::time::timeout(wait, request).await {
                Ok(Ok(answer)) => taker::taken(answer),
                Ok(Err(_)) | Err(_) => None,
            };
            (node, bytes)
        });
        let reports = futures_util::future::join_all(asked).await;
        (links, reports.into_iter().collect())
    }
}

/// The failure of a request whose answer this node does not read.
pub(super) fn unread(request: &str) -> Unreached {
    Unreached::Unanswered {
        reason: format!("the answer to a {request} is not one this node reads"),
    }
}
