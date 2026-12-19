//! A node's report: what it says of itself to another node of its Space, and what the others
//! said when this node's status asked them.
//!
//! A report is where the node stands with the registrations and what does not run there as
//! registered, read from its registry and its voter alone. Its numbers are for the node that
//! asked to read; its sentences are the node's own, as its status words them. A report is
//! shown and never stored: a node that gives none is said to be unknown, not shown as it last
//! was.
use crate::{
    following::Following,
    link::{Link, LinkStanding},
    store::{SqliteStore, report_request},
};
use enco_core::{NodeId, RegistrationId};
use enco_kernel::{Registry, RegistryError};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc, time::Duration};

/// How long a status waits for another node's report.
pub const REPORT_WAIT: Duration = Duration::from_secs(5);

/// What a node says of itself to another node of its Space that asks.
///
/// The sentences are in the words of the node's own status, where "this node" and "this host"
/// are the node that gave the report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    /// Why the node's voter in the control plane stopped; none while it runs.
    ///
    /// A stopped voter applies nothing more until Enco restarts on the node, so the node
    /// learns of no later registration.
    pub control_plane_stopped: Option<String>,
    /// The registration the node has followed through, by which it runs.
    pub followed: RegistrationId,
    /// That the node stays on `followed` after a try to move on failed; none otherwise.
    pub behind: Option<StaysBehind>,
    /// Every other situation of what the node runs, each as the line the node's own status
    /// shows for it.
    ///
    /// They are a plugin that is rolled back, stopped or otherwise not run as registered,
    /// plugins kept on another host's factory code, a configuration that runs in place of the
    /// registered one, a table or a use the node's host cannot serve, and a secret the node
    /// reads and cannot open. The home, Sessions and channels of the node are not among them.
    pub not_as_registered: Vec<String>,
}

/// That a node stays on the registration it has followed through while a later one is
/// accepted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StaysBehind {
    /// The registration the node could not move to: the latest accepted when it last tried.
    pub latest: RegistrationId,
    /// Why it could not, as the node's status says it.
    pub reason: String,
}

/// What came of asking another node for its report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Asked {
    /// The node gave its report.
    Reported(Report),
    /// The node gave no report this node reads within [`REPORT_WAIT`], so what it runs is not
    /// known.
    ///
    /// It did not answer in time, it let go of the request, or the two were no longer
    /// connected when the request was sent.
    Unanswered,
}

/// The other nodes of the Space as one status holds them: how this node's link stands with
/// each, and what each one it is connected with said of itself.
///
/// Both come from one sample of the link, so they agree: the nodes asked for a report are
/// exactly those the sample holds as connected. In JSON they are `links` and `reports`.
#[derive(Debug, Serialize)]
pub struct OtherNodes {
    links: BTreeMap<NodeId, LinkStanding>,
    reports: BTreeMap<NodeId, Asked>,
}

impl OtherNodes {
    /// Sample `link`, and ask every node the sample holds as connected for its report.
    ///
    /// The nodes are asked at once, and each has [`REPORT_WAIT`] to answer.
    pub async fn observe(link: &dyn Link) -> Self {
        let links = link.standings();
        let connected = links
            .iter()
            .filter(|(_, standing)| **standing == LinkStanding::Connected);
        let asked = connected.map(|(&node, _)| async move { (node, ask(link, node).await) });
        let reports = futures_util::future::join_all(asked).await;
        Self {
            reports: reports.into_iter().collect(),
            links,
        }
    }

    /// How this node's link stands with each other member it knows.
    pub fn links(&self) -> &BTreeMap<NodeId, LinkStanding> {
        &self.links
    }

    /// What came of asking `node` for its report; none for a node that was not asked, which is
    /// one this node was not connected with.
    pub fn report(&self, node: NodeId) -> Option<&Asked> {
        self.reports.get(&node)
    }
}

async fn ask(link: &dyn Link, node: NodeId) -> Asked {
    let answered = tokio::time::timeout(REPORT_WAIT, link.request(node, report_request())).await;
    let Ok(Ok(answer)) = answered else {
        return Asked::Unanswered;
    };
    match serde_json::from_slice(&answer) {
        Ok(report) => Asked::Reported(report),
        // Members of one Space version write the same report, so this is a defect.
        Err(error) => {
            tracing::error!(%node, %error, "another node's report is not one this node reads");
            Asked::Unanswered
        }
    }
}

/// Give this node's report to the other nodes that ask for it, until shutdown.
///
/// Each report is read from `registry` and from `store` when it is asked for. The requests
/// are taken from `store` from now on; one that this node fails to answer is let go of, and
/// the node that asked finds no report.
pub fn answer(store: Arc<SqliteStore>, registry: Arc<Registry>) -> Following {
    let mut requests = store.report_requests();
    Following::start(|stop| async move {
        loop {
            tokio::select! {
                () = stop.cancelled() => break,
                request = requests.recv() => match request {
                    Some(request) => match own(&store, &registry).await {
                        Ok(report) => request.answer(encoded(&report)),
                        Err(error) => {
                            tracing::error!(%error, "this node's report could not be read");
                        }
                    },
                    None => break,
                },
            }
        }
    })
}

/// This node's report, as its registry and its voter stand now.
async fn own(store: &SqliteStore, registry: &Registry) -> Result<Report, RegistryError> {
    let status = registry.status().await?;
    Report::of(&status, store.voter_stopped())
}

#[expect(
    clippy::expect_used,
    reason = "a report is a struct of strings, numbers and sequences with string keys, which JSON always represents"
)]
fn encoded(report: &Report) -> Vec<u8> {
    serde_json::to_vec(report).expect("a report serializes")
}
