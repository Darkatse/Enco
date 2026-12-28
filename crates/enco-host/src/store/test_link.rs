//! A link for the store's own tests, over which the tests are the other members.
use crate::{
    link::{Incoming, Link, LinkState, RelayCertError, RelayState, Unlinked, Unreached, Unserved},
    membership::{Applicant, RelayPass},
};
use async_trait::async_trait;
use enco_core::{DateTime, Member, NodeId, Relay, RelayUrl, Utc};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};
use tokio::sync::mpsc;

/// A link whose requests from the members come over a channel, and whose own get `answers` in
/// turn, then none. It stands with the members as `states` says.
pub(super) struct TestLink {
    incoming: tokio::sync::Mutex<mpsc::UnboundedReceiver<Incoming>>,
    answers: Mutex<std::vec::IntoIter<Result<Vec<u8>, Unreached>>>,
    states: BTreeMap<NodeId, LinkState>,
}

impl TestLink {
    /// The link, whose own requests get `answers` in turn, and where the members' requests are
    /// sent; it takes them for as long as the sender is kept.
    pub(super) fn answering(
        answers: Vec<Result<Vec<u8>, Unreached>>,
    ) -> (Arc<Self>, mpsc::UnboundedSender<Incoming>) {
        let (requests, incoming) = mpsc::unbounded_channel();
        let link = Arc::new(Self {
            incoming: tokio::sync::Mutex::new(incoming),
            answers: Mutex::new(answers.into_iter()),
            states: BTreeMap::new(),
        });
        (link, requests)
    }

    /// The link that stands with the members as `states` says, and over which nothing goes.
    pub(super) fn standing(states: BTreeMap<NodeId, LinkState>) -> Arc<Self> {
        let (_, incoming) = mpsc::unbounded_channel();
        Arc::new(Self {
            incoming: tokio::sync::Mutex::new(incoming),
            answers: Mutex::default(),
            states,
        })
    }
}

#[async_trait]
impl Link for TestLink {
    async fn request(&self, _: NodeId, _: Vec<u8>) -> Result<Vec<u8>, Unreached> {
        let answer = self.answers.lock().unwrap().next();
        answer.unwrap_or(Err(Unreached::Apart(None)))
    }

    async fn incoming(&self) -> Option<Incoming> {
        self.incoming.lock().await.recv().await
    }

    async fn applicant(&self) -> Option<Applicant> {
        None
    }

    async fn removed(&self) {
        std::future::pending().await
    }

    fn states(&self) -> BTreeMap<NodeId, LinkState> {
        self.states.clone()
    }

    fn relays(&self) -> BTreeMap<NodeId, RelayState> {
        Unlinked.relays()
    }

    fn unserved(&self, own: &Member) -> Unserved {
        Unlinked.unserved(own)
    }

    fn relay_pass(&self, expires_at: DateTime<Utc>) -> RelayPass {
        Unlinked.relay_pass(expires_at)
    }

    async fn relay_record(
        &self,
        url: RelayUrl,
        current: Option<&Relay>,
    ) -> Result<Relay, RelayCertError> {
        Unlinked.relay_record(url, current).await
    }
}
