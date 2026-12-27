//! A node's report: what it says of itself to another node of its Space, and what the others
//! said when this node's status asked them.
//!
//! A report is the machine the node runs on, whether its replica of the control plane goes on, and
//! of a node that runs what is registered, where it stands with the registrations. Its numbers are
//! for the node that asked to read; its sentences are the node's own, as its status words them. A
//! report is shown and never stored: a node that gives none is said to be unknown, not shown as it
//! last was.
use crate::{
    following::Following,
    link::LinkState,
    store::{SpaceStore, encoded},
};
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
    /// learns of no later registration or memory.
    pub control_plane_stopped: Option<String>,
    /// What the node runs; none on a witness, which runs nothing that is registered.
    pub runs: Option<RunsReport>,
}

/// What a node says of what it runs: by which registration, and what does not run as registered.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunsReport {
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

/// Sample how the link of `space` stands with each other member, and ask every one that the sample
/// holds as connected for its report.
///
/// The members are asked at once, and each has [`REPORT_WAIT`] to answer. Exactly those asked have
/// an entry among the reports.
pub(super) async fn ask_all(
    space: &SpaceStore,
) -> (BTreeMap<NodeId, LinkState>, BTreeMap<NodeId, Asked>) {
    let (links, reports) = space.ask_reports(REPORT_WAIT).await;
    let reports = reports.into_iter();
    let reports = reports.map(|(node, bytes)| (node, decode_report(node, bytes)));
    (links, reports.collect())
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

/// Give this node's report to each member that asks, until shutdown.
///
/// It names `machine`, which this node runs on, and is read from `space` and `registry` when it is
/// asked for; a witness has no `registry`. A report that cannot be read is let go of, and the
/// member that asked finds no answer.
pub fn give_reports(
    space: Arc<SpaceStore>,
    registry: Option<Arc<Registry>>,
    machine: Machine,
) -> Following {
    let questions = space.report_questions();
    let machine = Arc::new(machine);
    questions.answer_each(move |(), asked, stop| {
        let (space, registry, machine) = (space.clone(), registry.clone(), machine.clone());
        async move {
            let report = Report::of(&space, registry.as_deref(), &machine);
            match stop.run_until_cancelled(report).await {
                Some(Ok(report)) => asked.answer(encoded(&report)),
                Some(Err(error)) => {
                    tracing::error!(%error, "this node's report could not be given");
                }
                None => {}
            }
        }
    })
}

impl Report {
    /// The report of the node of `space`, which runs on `machine` and by `registry`, as they stand
    /// now.
    async fn of(
        space: &SpaceStore,
        registry: Option<&Registry>,
        machine: &Machine,
    ) -> Result<Self, RegistryError> {
        let runs = match registry {
            Some(registry) => Some(RunsReport::of(&registry.status().await?)?),
            None => None,
        };
        Ok(Self {
            machine: machine.clone(),
            control_plane_stopped: space.control_plane_stopped(),
            runs,
        })
    }
}
