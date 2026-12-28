//! Noticing that a member went silent, which falls to the replica that leads: every member answers
//! it every few seconds, those that do not vote as well.
//!
//! It only has the absence recorded. Who acts on that, and when, goes by the record, so it is no
//! matter which node noticed, nor that another one leads since.
use super::{KnownNodes, replica::Replica, submit::Submitter};
use crate::following::Following;
use chrono::Utc;
use enco_core::{CommandId, NodeId};
use enco_space::{Command, CommandBody};
use openraft::{Instant as _, type_config::async_runtime::WatchReceiver};
use std::{collections::BTreeMap, sync::Arc, time::Duration};
use tokio::time::Instant;

/// How long a member may be silent before it is recorded as absent: three heartbeats.
const SILENCE: Duration = Duration::from_secs(6);

/// How often the leader looks who is silent.
const LOOK_EVERY: Duration = Duration::from_secs(1);

/// Have `submitter` record every member that goes silent as absent, whenever `replica` leads, until
/// shutdown.
pub(super) fn start(replica: Replica, submitter: Arc<Submitter>) -> Following {
    Following::start(|stop| async move {
        let mut unanswered = Unanswered::default();
        let notice = async {
            loop {
                tokio::time::sleep(LOOK_EVERY).await;
                let nodes = replica.published.applied_nodes().borrow().clone();
                for (node, silent) in unanswered.silent(&replica, &nodes) {
                    begin_absence(&submitter, node, silent).await;
                }
            }
        };
        stop.run_until_cancelled(notice).await;
    })
}

/// Have the control plane record that `node` is absent, from which nothing was heard for as long as
/// `silent`.
///
/// When that fails, the node is still silent the next time someone looks.
async fn begin_absence(submitter: &Submitter, node: NodeId, silent: Duration) {
    let since = Utc::now() - silent;
    let body = CommandBody::BeginAbsence { node, since };
    let id = CommandId::new();
    if let Err(error) = submitter.submit(Command { id, body }).await {
        tracing::debug!(%error, %node, "that a member is absent was not recorded yet");
    }
}

/// The members that have not answered since this node came to lead, or since they became one.
#[derive(Default)]
struct Unanswered {
    /// When this first looked at each.
    since: BTreeMap<NodeId, Instant>,
}

impl Unanswered {
    /// The members among `nodes` that have been silent for [`SILENCE`] and are not recorded as
    /// absent, each with for how long; none while `replica` does not lead.
    ///
    /// One that has not answered at all counts from when this first looked at it.
    fn silent(&mut self, replica: &Replica, nodes: &KnownNodes) -> Vec<(NodeId, Duration)> {
        let answered = match &replica.raft.metrics().borrow_watched().heartbeat {
            Some(answered) if replica.leads() => answered.clone(),
            _ => {
                self.since.clear();
                return Vec::new();
            }
        };
        let mut silent = Vec::new();
        for (member, answered) in answered {
            let node = member.node;
            let span = match answered {
                Some(answered) => {
                    self.since.remove(&node);
                    answered.elapsed()
                }
                None => {
                    let since = self.since.entry(node).or_insert_with(Instant::now);
                    since.elapsed()
                }
            };
            let there = nodes.member(node).is_some() && !nodes.absent.contains_key(&node);
            if node != replica.node && there && span >= SILENCE {
                silent.push((node, span));
            }
        }
        silent
    }
}
