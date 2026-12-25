//! The other members, as this node goes on reaching each.
use super::Exchange;
use crate::store::KnownNodes;
use enco_core::{NodeId, NodeName};
use std::{collections::BTreeSet, future::Future, sync::Arc, time::Duration};
use tokio::{sync::watch, task::JoinSet};
use tokio_util::sync::CancellationToken;

/// How long this node waits before it asks a member again that gave no answer.
pub(in crate::store) const ASK_AGAIN_PAUSE: Duration = Duration::from_secs(1);

impl Exchange {
    /// The nodes the Space has records of, as the store applies them.
    pub(in crate::store) fn nodes(&self) -> watch::Receiver<Arc<KnownNodes>> {
        self.nodes.clone()
    }

    /// The name of `node` among the published members; none when it is not one.
    pub(in crate::store) fn member_name(&self, node: NodeId) -> Option<NodeName> {
        self.nodes
            .borrow()
            .members
            .iter()
            .find(|member| member.node == node)
            .map(|member| member.name.clone())
    }

    /// Start the task `with` gives for each other member, from when it is one, until `stop`; then
    /// wait until every task has ended.
    ///
    /// Each task ends by itself: at `stop`, or once its node is no member any more. A panic in one
    /// is raised again.
    pub(in crate::store) async fn with_each_member<F>(
        &self,
        stop: &CancellationToken,
        with: impl Fn(NodeId) -> F,
    ) where
        F: Future<Output = ()> + Send + 'static,
    {
        let mut nodes = self.nodes();
        let mut started = BTreeSet::from([self.this_node]);
        let mut tasks = JoinSet::new();
        loop {
            let members = nodes.borrow_and_update().members.clone();
            for member in members {
                if started.insert(member.node) {
                    tasks.spawn(with(member.node));
                }
            }
            let changed = stop.run_until_cancelled(nodes.changed()).await;
            if !matches!(changed, Some(Ok(()))) {
                break;
            }
        }
        stop.cancelled().await;
        while let Some(ended) = tasks.join_next().await {
            if let Err(error) = ended
                && let Ok(panic) = error.try_into_panic()
            {
                std::panic::resume_unwind(panic);
            }
        }
    }
}
