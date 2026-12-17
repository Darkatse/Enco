//! Links between nodes that share one process: a request is put in the queue of the member it
//! goes to, as the bytes its sender gave. Nothing here fails a link that is held.
use async_trait::async_trait;
use enco_core::NodeId;
use enco_host::{
    link::{Incoming, Link, Unreached},
    tickets::Applicant,
};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};
use tokio::sync::mpsc;

/// The links of the nodes of one test: where each linked node takes its requests.
#[derive(Clone, Default)]
pub struct Mesh(Arc<Mutex<BTreeMap<NodeId, mpsc::UnboundedSender<Incoming>>>>);

impl Mesh {
    /// The link of `node`, which takes the requests sent to the node from now on.
    ///
    /// A link the node had before takes no more: what waited there is let go of unanswered.
    pub fn link(&self, node: NodeId) -> Arc<MeshLink> {
        let (queue, incoming) = mpsc::unbounded_channel();
        self.0.lock().unwrap().insert(node, queue);
        Arc::new(MeshLink {
            mesh: self.clone(),
            incoming: tokio::sync::Mutex::new(incoming),
        })
    }
}

/// One node's link in a [`Mesh`].
pub struct MeshLink {
    mesh: Mesh,
    incoming: tokio::sync::Mutex<mpsc::UnboundedReceiver<Incoming>>,
}

#[async_trait]
impl Link for MeshLink {
    async fn request(&self, member: NodeId, request: Vec<u8>) -> Result<Vec<u8>, Unreached> {
        let unreached = |reason: &str| Unreached {
            reason: format!("{reason} {member}"),
        };
        let queue = self.mesh.0.lock().unwrap().get(&member).cloned();
        let queue = queue.ok_or_else(|| unreached("no link is held with"))?;
        let (incoming, answered) = Incoming::new(request);
        let gone = || unreached("the request was let go of by");
        queue.send(incoming).map_err(|_| gone())?;
        answered.await.map_err(|_| gone())
    }

    async fn incoming(&self) -> Option<Incoming> {
        self.incoming.lock().await.recv().await
    }

    async fn applicant(&self) -> Option<Applicant> {
        None
    }
}
