//! Having the control plane confirm this node, every few seconds.
//!
//! The node asks the one that leads how far the log goes, which a majority confirms, and is
//! confirmed once it has applied as far as that: it then has read every decision made before it
//! asked. One that reads there that it is absent has the control plane record that it is back.
//!
//! While it is not confirmed, it asks the members it is connected with which nodes the Space has
//! now. A node takes the log only from members it has a record of, and has their records from the
//! log. One that was away may have no record of the member that leads now, which joined meanwhile,
//! nor of the relay it is reached through. It stands with the others by the newest records any of
//! them has seen until its own log is as far. A member that is behind as well gives what it was
//! given. A node that is connected with none it knows stays behind.
use super::{network, replica::Replica, submit::Submitter, wire::Question};
use crate::following::Following;
use chrono::Utc;
use enco_core::{AbsenceId, CommandId};
use enco_space::{Command, CommandBody};
use openraft::raft::ReadPolicy;
use std::{convert::Infallible, sync::Arc, time::Duration};
use tokio::time::Instant;

/// How often this node asks to be confirmed, and how long it waits for that each time.
///
/// It asks at once when another node comes to lead, so a change of the leader keeps a node
/// unconfirmed for little longer than it takes.
const ASK_EVERY: Duration = Duration::from_secs(5);

/// Have the node of `replica` confirmed again and again until shutdown, and have it recorded as
/// back through `submitter` whenever it reads that it is absent.
pub(super) fn start(replica: Replica, submitter: Arc<Submitter>) -> Following {
    let confirming = Confirming { replica, submitter };
    Following::start(|stop| async move {
        stop.run_until_cancelled(confirming.run()).await;
    })
}

struct Confirming {
    replica: Replica,
    submitter: Arc<Submitter>,
}

impl Confirming {
    async fn run(self) -> Infallible {
        loop {
            let (replica, next) = (&self.replica, Instant::now() + ASK_EVERY);
            let leader = replica.leader();
            let another_leads = replica.next_leader(leader);
            tokio::pin!(another_leads);
            let confirmed = tokio::select! {
                confirmed = self.confirm() => confirmed,
                () = &mut another_leads => continue,
                () = tokio::time::sleep_until(next) => false,
            };
            if confirmed && let Some(absence) = self.absence() {
                self.end_absence(absence).await;
            }
            let catch_up = async {
                if !confirmed {
                    for nodes in replica.exchange.ask_newest_nodes(ASK_EVERY).await {
                        replica.published.offer_nodes(Arc::new(nodes));
                    }
                }
                tokio::time::sleep_until(next).await;
            };
            tokio::select! {
                () = catch_up => {}
                () = &mut another_leads => {}
                () = replica.lease.wanted() => {}
            }
        }
    }

    /// Ask the one that leads to confirm this node, and wait until it is; whether that came about.
    async fn confirm(&self) -> bool {
        let replica = &self.replica;
        let (asked, at) = (replica.lease.now(), Utc::now());
        let decided = match replica.leader() {
            None => None,
            Some(leader) if leader == replica.node => replica.read_index().await,
            Some(leader) => {
                let question = Question::ReadIndex;
                let answer = network::ask(&replica.exchange, leader, &question).await;
                answer.unwrap_or(None)
            }
        };
        let Some(decided) = decided else {
            return false;
        };
        let mut applied = replica.published.applied();
        let has_it = applied.wait_for(|applied| *applied >= Some(decided)).await;
        if has_it.is_err() {
            return false;
        }
        replica.lease.confirm(asked, at);
        true
    }

    /// The absence this node is in, by what it has applied.
    fn absence(&self) -> Option<AbsenceId> {
        let nodes = self.replica.published.applied_nodes();
        nodes.borrow().absent.get(&self.replica.node).copied()
    }

    /// Have the control plane record that this node is back from `absence`.
    ///
    /// When that fails it is tried again the next time the node is confirmed.
    async fn end_absence(&self, absence: AbsenceId) {
        let body = CommandBody::EndAbsence {
            absence,
            at: Utc::now(),
        };
        let id = CommandId::new();
        if let Err(error) = self.submitter.submit(Command { id, body }).await {
            tracing::debug!(%error, "that this node is back was not recorded yet");
        }
    }
}

impl Replica {
    /// How far the log goes, as a majority confirms now that no other node has led since; none when
    /// it does not, or this node does not lead.
    ///
    /// Whoever has applied as far as that has read every decision made before this was called.
    pub(super) async fn read_index(&self) -> Option<u64> {
        let read = self.raft.get_read_linearizer(ReadPolicy::ReadIndex).await;
        let read = read.inspect_err(|error| tracing::debug!(%error, "no majority confirms a read"));
        Some(read.ok()?.read_log_id().log_id().index())
    }
}
