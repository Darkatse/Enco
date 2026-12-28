//! Keeping up with the control plane, by asking the other members which nodes the Space has now.
//!
//! A node takes the log only from members it has a record of, and has their records from the log.
//! One that was away may have no record of the member that leads now, which joined meanwhile, nor
//! of the relay it is reached through. It then asks the members it is still connected with for the
//! newest records they have seen, and stands with the others by those until its own log is as far.
//! A member that is behind as well gives what it was given. A node that is connected with none it
//! knows stays behind.
use super::{replica::Replica, standing::Standing};
use crate::following::Following;
use openraft::{Instant, type_config::async_runtime::WatchReceiver};
use std::{sync::Arc, time::Duration};

/// How long a node may hear nothing from the one that leads before it asks, and how long it waits
/// before it asks again.
///
/// It is more than two heartbeats, so a node that keeps up asks nothing.
const SILENCE: Duration = Duration::from_secs(5);

/// Have the node of `replica` ask the others for newer records of the Space's nodes whenever it does
/// not keep up with the control plane, until shutdown.
///
/// The members it is connected with give them.
pub(super) fn start(replica: Replica) -> Following {
    Following::start(|stop| async move {
        let keep_up = async {
            loop {
                tokio::time::sleep(SILENCE).await;
                if !keeps_up(&replica) {
                    for nodes in replica.exchange.ask_newest_nodes(SILENCE).await {
                        replica.published.offer_nodes(Arc::new(nodes));
                    }
                }
            }
        };
        stop.run_until_cancelled(keep_up).await;
    })
}

/// Whether the node of `replica` keeps up with the control plane, as far as it can tell.
///
/// It does when it heard from the one that leads within [`SILENCE`], or leads itself and takes
/// commands. Leading alone says nothing: a node goes on leading while a majority is away, and may
/// never hear that the others went on without it.
fn keeps_up(replica: &Replica) -> bool {
    let heard = replica
        .raft
        .server_metrics()
        .borrow_watched()
        .last_leader_contact;
    heard.is_some_and(|heard| heard.elapsed() < SILENCE)
        || replica.standing(&replica.exchange.links()) == Standing::LedBy(replica.node)
}
