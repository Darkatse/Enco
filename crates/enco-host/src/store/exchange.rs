//! What this node and the other members of the Space say to one another over the link.
//!
//! `Exchange` is its one owner in the store: it holds the link and the published nodes, sends
//! this node's requests and answers theirs. The replica takes the log in the order it arrived, and
//! no other request waits for it; content counts only once it matches its address. The inputs that a
//! member hands over are accepted here as any others. A request for the node's report goes to the
//! host, which writes the answer: the store carries the bytes of a report and reads none.
mod content;
mod inbound;
mod inputs;
mod members;
#[cfg(test)]
mod tests;
mod trees;
mod wire;

use super::{KnownNodes, SqliteStore, StoreError, content::Contents, tree_commits::CopyEnd};
use crate::link::{Incoming, Link, LinkState, RelayState, Unreached, Unserved};
pub(super) use content::ObtainError;
use enco_core::{Member, NodeId};
use inbound::Inbound;
pub(super) use inputs::{InputAnswer, InputsAnswer};
pub(super) use members::ASK_AGAIN_PAUSE;
use std::{
    collections::BTreeMap,
    future::Future,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};
use tokio::{
    sync::{mpsc, watch},
    task::JoinSet,
};
use tokio_util::sync::CancellationToken;
pub(super) use trees::{CopyNext, Next, Trees};
pub(super) use wire::{BODY_MAX_BYTES, GetAnswer};

/// The one owner in the store of what this node says to the other members and how it answers
/// what they ask.
pub(super) struct Exchange {
    link: Arc<dyn Link>,
    this_node: NodeId,
    nodes: watch::Receiver<Arc<KnownNodes>>,
    contents: Arc<Contents>,
    trees: Trees,
    reports: ReportRequests,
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
    /// Content is read from `contents`, and what is fetched is stored there. What the members ask
    /// of trees is answered from `trees`, which also take the inputs the members hand over.
    pub(super) fn new(
        link: Arc<dyn Link>,
        this_node: NodeId,
        nodes: watch::Receiver<Arc<KnownNodes>>,
        contents: Arc<Contents>,
        trees: Trees,
    ) -> Arc<Self> {
        Arc::new(Self {
            link,
            this_node,
            nodes,
            contents,
            trees,
            reports: ReportRequests::default(),
        })
    }

    /// Answer what the other members ask this node from now on, until [`Serving::stop`] or until
    /// the link takes no more.
    ///
    /// Log appends go to `on_append` one at a time, in the order they arrived. Handed commands go
    /// to `on_submit`, and puts and gets of content, questions for commits and inputs are answered
    /// here, each on its own, so that none waits for another. Requests for the node's report go to
    /// whoever takes [`Exchange::report_requests`]. A request that does not decode, or that its
    /// handler answers with none, goes unanswered: its sender finds no answer. An answer that
    /// panics loses only itself, and [`Serving::stop`] reports the first such panic.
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

    /// Take the members' requests for this node's report from now on.
    pub(super) fn report_requests(&self) -> mpsc::UnboundedReceiver<Incoming> {
        self.reports.take()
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

    /// What `member` has of the trees in `copies` after where each ends, as soon as there is
    /// something: the commits that follow, each tree's in order.
    ///
    /// It waits as long as the connection lasts, and dropping the future gives the question up.
    /// An answer this node does not read counts as no answer.
    pub(super) async fn commits(
        &self,
        member: NodeId,
        copies: &[CopyEnd],
    ) -> Result<Vec<CopyNext>, Unreached> {
        let unanswered = |error: StoreError| Unreached::Unanswered {
            reason: error.to_string(),
        };
        let question = super::encode(&copies).map_err(unanswered)?;
        let request = wire::encode_commits(question.as_bytes());
        let answer = self.link.request(member, request).await?;
        trees::decoded(answer).await.map_err(unanswered)
    }
}

impl SqliteStore {
    /// Take the members' requests for this node's report from now on, in the order they arrive,
    /// for the host to answer.
    ///
    /// Whoever took them before gets no more. A request that arrives while no one takes them, or
    /// that is never answered, is let go of: its sender finds no answer.
    pub(crate) fn report_requests(&self) -> mpsc::UnboundedReceiver<Incoming> {
        self.exchange.report_requests()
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

    /// How this node's link stands with each other member now.
    pub(crate) fn links(&self) -> BTreeMap<NodeId, LinkState> {
        self.exchange.states()
    }

    /// How this node stands with the relay each member's record declares, as its link has it.
    pub(crate) fn relays(&self) -> BTreeMap<NodeId, RelayState> {
        self.exchange.relays()
    }

    /// What `own`, this node's record, declares that this node does not serve now, as its link
    /// has it.
    pub(crate) fn unserved(&self, own: &Member) -> Unserved {
        self.exchange.unserved(own)
    }
}

/// Where the members' requests for this node's report go: to the host, while it takes them.
///
/// A request that arrives while no one takes them is let go of at once, so the link does not
/// hold it open for an answer that no one is giving.
#[derive(Clone, Default)]
struct ReportRequests(Arc<Mutex<Option<mpsc::UnboundedSender<Incoming>>>>);

impl ReportRequests {
    /// Take the requests that arrive from now on; whoever took them before gets no more.
    fn take(&self) -> mpsc::UnboundedReceiver<Incoming> {
        let (taker, requests) = mpsc::unbounded_channel();
        *self.taker() = Some(taker);
        requests
    }

    /// Hand `request` to whoever takes the requests, and let go of it when no one does.
    fn hand(&self, request: Incoming) {
        if let Some(taker) = self.taker().as_ref() {
            // The request comes back when the taker is gone, and is let go of here.
            let _ = taker.send(request);
        }
    }

    fn taker(&self) -> std::sync::MutexGuard<'_, Option<mpsc::UnboundedSender<Incoming>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The failure of a request whose answer this node does not read.
fn unread(request: &str) -> Unreached {
    Unreached::Unanswered {
        reason: format!("the answer to a {request} is not one this node reads"),
    }
}
