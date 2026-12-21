//! Links between nodes that share one process: a request is put in the queue of the member it
//! goes to, as the bytes its sender gave. Nothing here fails a link that is held, but a test
//! parts two nodes and mends them again.
use async_trait::async_trait;
use enco_core::NodeId;
use enco_host::{
    link::{Apart, Incoming, Link, LinkState, Unreached},
    membership::Applicant,
};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};
use tokio::sync::mpsc;

/// The links of the nodes of one test: where each linked node takes its requests, and which
/// pairs are parted.
#[derive(Clone, Default)]
pub struct Mesh {
    queues: Arc<Mutex<BTreeMap<NodeId, mpsc::UnboundedSender<Incoming>>>>,
    parted: Arc<Mutex<BTreeMap<(NodeId, NodeId), Apart>>>,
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
        })
    }

    /// Part `from` from `to`: requests from `from` to `to` fail with [`Unreached::Apart`], and
    /// `from`'s states report `apart` for `to`.
    pub fn part(&self, from: NodeId, to: NodeId, apart: Apart) {
        self.parted.lock().unwrap().insert((from, to), apart);
    }

    /// Mend the pair: requests from `from` to `to` go through again.
    pub fn mend(&self, from: NodeId, to: NodeId) {
        self.parted.lock().unwrap().remove(&(from, to));
    }
}

/// One node's link in a [`Mesh`].
pub struct MeshLink {
    node: NodeId,
    mesh: Mesh,
    incoming: tokio::sync::Mutex<mpsc::UnboundedReceiver<Incoming>>,
}

#[async_trait]
impl Link for MeshLink {
    async fn request(&self, member: NodeId, request: Vec<u8>) -> Result<Vec<u8>, Unreached> {
        if let Some(apart) = self
            .mesh
            .parted
            .lock()
            .unwrap()
            .get(&(self.node, member))
            .cloned()
        {
            return Err(Unreached::Apart(Some(apart)));
        }
        let queue = self.mesh.queues.lock().unwrap().get(&member).cloned();
        let Some(queue) = queue else {
            return Err(Unreached::Apart(None));
        };
        let (incoming, answered) = Incoming::new(request);
        // What the queue does not take was not sent; what it took may have reached the member.
        queue.send(incoming).map_err(|_| Unreached::Apart(None))?;
        answered.await.map_err(|_| Unreached::Unanswered {
            reason: format!("the request was let go of by {member}"),
        })
    }

    async fn incoming(&self) -> Option<Incoming> {
        self.incoming.lock().await.recv().await
    }

    async fn applicant(&self) -> Option<Applicant> {
        None
    }

    fn states(&self) -> BTreeMap<NodeId, LinkState> {
        let parted = self.mesh.parted.lock().unwrap();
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
}
