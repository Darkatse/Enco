//! A node's report: what it says of itself to another node of its Space, and what the others
//! said when this node's status asked them.
//!
//! A report is the machine the node runs on, where the node stands with the registrations and
//! what does not run there as registered, read from its registry and its replica of the control
//! plane alone. Its numbers are for the node that asked to read; its sentences are the node's
//! own, as its status words them. A report is shown and never stored: a node that gives none is
//! said to be unknown, not shown as it last was.
use crate::{following::Following, link::LinkState, store::SqliteStore};
use enco_core::{Machine, NodeId, RegistrationId};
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
    /// The machine the node runs on.
    pub machine: Machine,
    /// Why the node's replica of the control plane stopped; none while it runs.
    ///
    /// A stopped replica applies nothing more until Enco restarts on the node, so the node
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
    links: BTreeMap<NodeId, LinkState>,
    reports: BTreeMap<NodeId, Asked>,
}

impl OtherNodes {
    /// Sample the store's link states, and ask every node the sample holds as connected for its
    /// report.
    ///
    /// The nodes are asked at once, and each has [`REPORT_WAIT`] to answer.
    pub async fn observe(store: &SqliteStore) -> Self {
        let (links, raw_reports) = store.ask_reports(REPORT_WAIT).await;
        let reports = raw_reports
            .into_iter()
            .map(|(node, bytes)| (node, decode_report(node, bytes)))
            .collect();
        Self { links, reports }
    }

    /// How this node's link stands with each other member it knows.
    pub fn links(&self) -> &BTreeMap<NodeId, LinkState> {
        &self.links
    }

    /// What came of asking `node` for its report; none for a node that was not asked, which is
    /// one this node was not connected with.
    pub fn report(&self, node: NodeId) -> Option<&Asked> {
        self.reports.get(&node)
    }
}

fn decode_report(node: NodeId, bytes: Option<Vec<u8>>) -> Asked {
    let Some(answer) = bytes else {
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
/// Each report names `machine`, which this node runs on, and is read from `registry` and from
/// `store` when it is asked for. The requests
/// are taken from `store` from now on; one that this node fails to answer is let go of, and
/// the node that asked finds no report.
pub fn answer(store: Arc<SqliteStore>, registry: Arc<Registry>, machine: Machine) -> Following {
    let mut requests = store.report_requests();
    Following::start(|stop| async move {
        loop {
            tokio::select! {
                () = stop.cancelled() => break,
                request = requests.recv() => match request {
                    Some(request) => match own(&store, &registry, &machine).await {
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

/// This node's report, as its registry and its replica stand now.
async fn own(
    store: &SqliteStore,
    registry: &Registry,
    machine: &Machine,
) -> Result<Report, RegistryError> {
    let status = registry.status().await?;
    Report::of(machine.clone(), &status, store.control_plane_stopped())
}

#[expect(
    clippy::expect_used,
    reason = "a report is a struct of strings, numbers and sequences with string keys, which JSON always represents"
)]
fn encoded(report: &Report) -> Vec<u8> {
    serde_json::to_vec(report).expect("a report serializes")
}
