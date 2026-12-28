//! Links between nodes that share one process: a request is put in the queue of the member it
//! goes to, as the bytes its sender gave. Nothing here fails a link that is held, but a test
//! parts two nodes, which lets go of what waits between them, and mends them again.
use async_trait::async_trait;
use enco_core::{Member, NodeId, Relay, RelayCertificate, RelayUrl};
use enco_host::{
    link::{
        Apart, Incoming, Link, LinkState, RelayCertError, RelayState, Unlinked, Unreached, Unserved,
    },
    membership::{Applicant, RelayPass},
};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};
use tokio::sync::{Notify, mpsc, watch};
use tokio_util::sync::CancellationToken;

/// The links of the nodes of one test: where each linked node takes its requests, which pairs
/// are parted, where a request or a node that issues the certificate of its relay stops, and which
/// nodes are told that they were removed.
#[derive(Clone)]
pub struct Mesh {
    queues: Arc<Mutex<BTreeMap<NodeId, mpsc::UnboundedSender<Incoming>>>>,
    parted: watch::Sender<BTreeMap<(NodeId, NodeId), Apart>>,
    requesting: Arc<Mutex<PausedRequests>>,
    issuing: Arc<Mutex<Option<Arc<Pause>>>>,
    /// What is cancelled once a node is told that it was removed, by node.
    told_removed: Arc<Mutex<BTreeMap<NodeId, CancellationToken>>>,
}

/// Where the next request from one node to another stops, by the two.
type PausedRequests = BTreeMap<(NodeId, NodeId), Arc<Pause>>;

/// A place where a node, or a request of one, stops until the test lets it go on.
#[derive(Default)]
pub struct Pause {
    /// The node got there.
    pub reached: Notify,
    /// The node may go on.
    pub resume: Notify,
}

impl Default for Mesh {
    fn default() -> Self {
        Self {
            queues: Arc::default(),
            parted: watch::Sender::new(BTreeMap::new()),
            requesting: Arc::default(),
            issuing: Arc::default(),
            told_removed: Arc::default(),
        }
    }
}

impl Mesh {
    /// The link of `node`, which takes the requests sent to the node from now on.
    ///
    /// A link the node had before takes no more: what waited there is let go of unanswered.
    pub fn link(&self, node: NodeId) -> Arc<MeshLink> {
        let (queue, incoming) = mpsc::unbounded_channel();
        self.queues.lock().unwrap().insert(node, queue);
        Arc::new(MeshLink {
            node,
            mesh: self.clone(),
            incoming: tokio::sync::Mutex::new(incoming),
            closed: CancellationToken::new(),
        })
    }

    /// Part `from` from `to`: requests from `from` to `to` fail with [`Unreached::Apart`], those
    /// that wait for an answer find none, and `from`'s states report `apart` for `to`.
    pub fn part(&self, from: NodeId, to: NodeId, apart: Apart) {
        self.parted.send_modify(|parted| {
            parted.insert((from, to), apart);
        });
    }

    /// Tell `node` that it was removed from the Space, as a member connected with it does.
    pub fn tell_removed(&self, node: NodeId) {
        self.told_removed(node).cancel();
    }

    fn told_removed(&self, node: NodeId) -> CancellationToken {
        let mut told = self.told_removed.lock().unwrap();
        told.entry(node).or_default().clone()
    }

    /// Stop the next request from `from` to `to` before `to` gets it; no other request waits for it.
    pub fn pause_request(&self, from: NodeId, to: NodeId) -> Arc<Pause> {
        let pause = Arc::<Pause>::default();
        let mut requesting = self.requesting.lock().unwrap();
        requesting.insert((from, to), pause.clone());
        pause
    }

    /// Stop the next node that issues the certificate of its relay before it does.
    pub fn pause_issuing(&self) -> Arc<Pause> {
        let pause = Arc::<Pause>::default();
        *self.issuing.lock().unwrap() = Some(pause.clone());
        pause
    }

    /// Mend the pair: requests from `from` to `to` go through again.
    pub fn mend(&self, from: NodeId, to: NodeId) {
        self.parted.send_modify(|parted| {
            parted.remove(&(from, to));
        });
    }
}

/// One node's link in a [`Mesh`].
pub struct MeshLink {
    node: NodeId,
    mesh: Mesh,
    incoming: tokio::sync::Mutex<mpsc::UnboundedReceiver<Incoming>>,
    closed: CancellationToken,
}

impl MeshLink {
    /// Close the link, as a host does before its store: what waits for an answer, sent by this node
    /// or to it, finds none.
    ///
    /// A replica that stops waits for the requests it has under way, and a member whose store is
    /// closed answers none.
    pub async fn close(&self) {
        self.closed.cancel();
        let mut incoming = self.incoming.lock().await;
        incoming.close();
        while incoming.try_recv().is_ok() {}
    }
}

#[async_trait]
impl Link for MeshLink {
    async fn request(&self, member: NodeId, request: Vec<u8>) -> Result<Vec<u8>, Unreached> {
        let pair = (self.node, member);
        let mut parted = self.mesh.parted.subscribe();
        if let Some(apart) = parted.borrow_and_update().get(&pair) {
            return Err(Unreached::Apart(Some(apart.clone())));
        }
        let pause = self.mesh.requesting.lock().unwrap().remove(&pair);
        if let Some(pause) = pause {
            pause.reached.notify_one();
            pause.resume.notified().await;
        }
        let queue = self.mesh.queues.lock().unwrap().get(&member).cloned();
        let Some(queue) = queue else {
            return Err(Unreached::Apart(None));
        };
        let (incoming, answered) = Incoming::new(self.node, request);
        // What the queue does not take was not sent; what it took may have reached the member.
        queue.send(incoming).map_err(|_| Unreached::Apart(None))?;
        let unanswered = |reason| Unreached::Unanswered { reason };
        tokio::select! {
            answered = answered => answered
                .map_err(|_| unanswered(format!("the request was let go of by {member}"))),
            _ = parted.wait_for(|parted| parted.contains_key(&pair)) => {
                Err(unanswered(format!("the link with {member} was lost")))
            }
            () = self.closed.cancelled() => Err(unanswered("this node's link closed".into())),
        }
    }

    async fn incoming(&self) -> Option<Incoming> {
        let mut incoming = self.incoming.lock().await;
        self.closed
            .run_until_cancelled(incoming.recv())
            .await
            .flatten()
    }

    async fn applicant(&self) -> Option<Applicant> {
        None
    }

    async fn removed(&self) {
        self.mesh.told_removed(self.node).cancelled().await;
    }

    fn states(&self) -> BTreeMap<NodeId, LinkState> {
        let parted = self.mesh.parted.borrow();
        self.mesh
            .queues
            .lock()
            .unwrap()
            .keys()
            .filter(|node| **node != self.node)
            .map(|node| {
                let state = parted
                    .get(&(self.node, *node))
                    .cloned()
                    .map_or(LinkState::Connected, LinkState::Apart);
                (*node, state)
            })
            .collect()
    }

    fn relays(&self) -> BTreeMap<NodeId, RelayState> {
        Unlinked.relays()
    }

    fn unserved(&self, own: &Member) -> Unserved {
        Unlinked.unserved(own)
    }

    fn relay_pass(&self, expires_at: enco_core::DateTime<enco_core::Utc>) -> RelayPass {
        Unlinked.relay_pass(expires_at)
    }

    async fn relay_record(
        &self,
        url: RelayUrl,
        _: Option<&Relay>,
    ) -> Result<Relay, RelayCertError> {
        let pause = self.mesh.issuing.lock().unwrap().take();
        if let Some(pause) = pause {
            pause.reached.notify_one();
            pause.resume.notified().await;
        }
        // Text only: no node of a mesh serves a relay.
        let certificate = RelayCertificate::new(format!("certificate of {}", self.node));
        Ok(Relay { url, certificate })
    }
}
