//! The other members, as this node goes on reaching each.
use super::Exchange;
use enco_core::{NodeId, NodeName};
use std::{collections::BTreeSet, future::Future, time::Duration};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

/// How long this node waits before it asks a member again that gave no answer.
pub(in crate::store) const ASK_AGAIN_PAUSE: Duration = Duration::from_secs(1);

impl Exchange {
    /// The name of `node` among the members, by the newest records this node has seen; none when it
    /// is not one.
    pub(in crate::store) fn member_name(&self, node: NodeId) -> Option<NodeName> {
        let nodes = self.published.newest_nodes();
        let nodes = nodes.borrow();
        nodes.member(node).map(|member| member.name.clone())
    }

    /// Whether `node` is a full node among the members this node has applied.
    pub(in crate::store) fn is_full_node(&self, node: NodeId) -> bool {
        let nodes = self.published.applied_nodes();
        nodes.borrow().full_nodes().any(|full| full.node == node)
    }

    /// Start the task `with` gives for each other full node, from when it is a member, until
    /// `stop`; then wait until every task has ended.
    ///
    /// Each task ends by itself: at `stop`, or once its node is no member any more. A panic in one
    /// is raised again.
    pub(in crate::store) async fn with_each_full_node<F>(
        &self,
        stop: &CancellationToken,
        with: impl Fn(NodeId) -> F,
    ) where
        F: Future<Output = ()> + Send + 'static,
    {
        let mut nodes = self.published.applied_nodes();
        let mut started = BTreeSet::from([self.this_node]);
        let mut tasks = JoinSet::new();
        loop {
            let members = nodes.borrow_and_update().clone();
            for full in members.full_nodes() {
                if started.insert(full.node) {
                    tasks.spawn(with(full.node));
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
