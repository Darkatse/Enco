//! What a node says of itself reaches the node that asks: where it stands with the latest
//! registration, why it stays behind, and what does not run there as registered. A node that
//! gives no report, or that is out of reach, is not shown as it last was.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "test helpers fail by panicking"
)]
use crate::support::{
    space::{self, apply, caught_up, write_configuration},
    *,
};
use enco_core::*;
use enco_host::{
    link::Apart,
    status::{
        Asked, AttentionKind, CallStep, OwnerAction, REPORT_WAIT, Report, RunsReport, Said, Status,
        Step,
    },
};
use std::sync::Arc;

/// The report `page` holds of `node`, which gave one.
fn reported<'a>(page: &'a Status, node: &space::Node) -> &'a Report {
    match page.node.member.reports.get(&node.store.member().node) {
        Some(Asked::Reported(report)) => report,
        other => panic!("the node gave a report: {other:?}"),
    }
}

/// What `node` says of what it runs in the report `page` holds of it.
fn runs<'a>(page: &'a Status, node: &space::Node) -> &'a RunsReport {
    reported(page, node).runs.as_ref().unwrap()
}

/// What `page` lists as said by another node, each with its next steps.
fn said(page: &Status) -> Vec<(String, enco_host::status::Steps)> {
    page.attention()
        .into_iter()
        .filter_map(|item| match item.kind {
            AttentionKind::OtherNode { node, says } => {
                let says = match says {
                    Said::ControlPlaneStopped { .. } => "stopped",
                    Said::Behind { .. } => "behind",
                    Said::NotAsRegistered { .. } => "not as registered",
                };
                Some((format!("{node} {says}"), item.next))
            }
            _ => None,
        })
        .collect()
}

/// The steps about what the node named `node` says of what it runs: its own status is read.
fn its_status(node: &str) -> (Vec<Step>, Option<Vec<Step>>) {
    let node: NodeName = node.parse().unwrap();
    (
        vec![Step::Call(CallStep::NodeStatus { node: node.clone() })],
        Some(vec![Step::AskOwner(OwnerAction::NodeStatus { node })]),
    )
}

/// A node that stays behind what another registered says so to that node, in the words of its
/// own status. The node that registered repairs it from its own home, and the other then says
/// that it runs the latest registration.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_node_that_stays_behind_says_why_to_the_node_that_registered() {
    let unreachable = Failure {
        code: code::PROVIDER_NETWORK.into(),
        message: "the service cannot be reached from here".into(),
        retryable: false,
    };
    // The use is probed by each try for the registration that brings it: the one the node makes
    // by itself when the registration reaches it, and the one the scene asks for.
    let failing = ScriptedProvider::new(vec![Err(unreachable.clone()), Err(unreachable)]);
    // The first node probes it once, when the endpoint takes effect there instead.
    let answering = ScriptedProvider::new(vec![reply("probe")]);
    let (_mesh, first, second) = space::two_nodes(answering, failing).await;
    let before = second.kernel.registry().status().await.unwrap().followed;
    assert_eq!(runs(&first.status().await, &second).followed, before);
    assert!(said(&first.status().await).is_empty());

    // An endpoint in effect on the second node alone, which the default profile tries first.
    let mut document = configuration();
    let mut extra = document["endpoint"]["reply"].clone();
    extra["model"] = "extra".into();
    extra["nodes"] = serde_json::json!(["second"]);
    document["endpoint"]["extra"] = extra;
    document["profile"]["default"]["reply"] = serde_json::json!(["extra", "reply"]);
    write_configuration(&first, &document);
    let registered = apply(&first).await.registered().unwrap().registration.id;
    assert!(caught_up(&second, &first).await.behind.is_some());

    let page = first.status().await;
    let report = runs(&page, &second);
    assert_eq!(report.followed, before);
    let stays = report.behind.as_ref().unwrap();
    assert_eq!(stays.latest, registered);
    // The reason is the sentence the second node's own status shows.
    let own = second.status().await.document(None);
    assert!(own.contains(&stays.reason), "{own}\n{}", stays.reason);
    assert!(
        stays
            .reason
            .contains("the service cannot be reached from here")
    );
    assert!(report.not_as_registered.is_empty());
    let listed = said(&page);
    let [(what, next)] = &listed[..] else {
        panic!("one situation is listed: {:?}", listed.len());
    };
    assert_eq!(what, "second behind");
    assert_eq!(
        (next.first.clone(), next.alternative.clone()),
        its_status("second")
    );
    assert!(page.document(None).contains(&stays.reason));
    let look = r#"see what to do there with `self_status {"node":"second"}`"#;
    assert!(page.document(None).contains(look));
    // In JSON the report sits under the node's identity, beside how the link stands with it.
    let other = second.store.member().node.to_string();
    let json = serde_json::to_value(&page).unwrap();
    assert_eq!(json["node"]["links"][&other]["kind"], "connected");
    let report = &json["node"]["reports"][&other];
    assert_eq!(report["kind"], "reported");
    let report = &report["runs"];
    assert_eq!(report["followed"], serde_json::json!(before));
    assert_eq!(report["behind"]["latest"], serde_json::json!(registered));

    // The first node registers that the endpoint is in effect on itself instead.
    document["endpoint"]["extra"]["nodes"] = serde_json::json!(["first"]);
    write_configuration(&first, &document);
    let repaired = apply(&first).await.registered().unwrap().registration.id;
    assert!(caught_up(&second, &first).await.behind.is_none());
    let page = first.status().await;
    let report = runs(&page, &second);
    assert_eq!(report.followed, repaired);
    assert!(report.behind.is_none());
    assert!(said(&page).is_empty());
    // The page lists what machine the other node runs on, as that node said.
    let there = &reported(&page, &second).machine;
    assert_eq!(*there, machine());
    let line = format!("{there} · at registration {repaired}\n");
    assert!(
        page.document(None).contains(&line),
        "{}",
        page.document(None)
    );
    second.stop().await;
    first.stop().await;
}

/// The one line `report` gives of what does not run as registered.
fn line(report: &RunsReport) -> &str {
    let [line] = &report.not_as_registered[..] else {
        panic!("one line is given: {:?}", report.not_as_registered);
    };
    line
}

/// That `page`, of another node than `node`, lists `line` as what `node`, named `name`, says
/// does not run there as registered, with the steps about it; `node`'s own status shows
/// the same line.
async fn assert_listed_as_said(page: &Status, node: &space::Node, name: &str, line: &str) {
    assert!(node.status().await.document(None).contains(line));
    assert!(page.document(None).contains(line));
    let listed = said(page);
    let [(what, next)] = &listed[..] else {
        panic!("one situation is listed: {:?}", listed.len());
    };
    assert_eq!(*what, format!("{name} not as registered"));
    assert_eq!(
        (next.first.clone(), next.alternative.clone()),
        its_status(name)
    );
}

/// A configuration a node rolled back is among what it says to the other, as the line of its
/// own status.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn what_does_not_run_as_registered_on_a_node_is_listed_on_the_other() {
    let provider = ScriptedProvider::new(vec![]);
    let (_mesh, first, second) = space::two_nodes(provider.clone(), provider).await;
    let mut document = configuration();
    document["run"] = serde_json::json!({"max_rounds": 7});
    write_configuration(&first, &document);
    let registered = apply(&first).await.registered().unwrap().registration.id;
    assert_eq!(caught_up(&second, &first).await.followed, registered);
    second.kernel.registry().rollback().await.unwrap();

    let page = first.status().await;
    let report = runs(&page, &second);
    assert_eq!(report.followed, registered);
    assert!(report.behind.is_none());
    assert_listed_as_said(&page, &second, "second", line(report)).await;
    second.stop().await;
    first.stop().await;
}

/// A node that keeps a plugin on another host's factory code, because the move to its own
/// host's was declined, says so to the other node: once, as its own status does.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn plugins_a_node_keeps_on_another_hosts_factory_code_are_listed_on_the_other() {
    // Either host's fixture composes; only the first host's takes the option the profile gives.
    let hosts = || {
        let runtime = Arc::new(ScriptedRuntime::default());
        runtime.insert(FACTORY_BYTES, composing("style", vec![]));
        runtime.insert(b"new", composing("mood", vec![]));
        runtime.insert(COMPOSER_BYTES, composer_loaded(Arc::new(TestComposer)));
        runtime
    };
    let mesh = Mesh::default();
    let first = space::founded_with(&mesh, hosts()).await;
    let home = tempfile::tempdir().unwrap();
    space::join(&mesh, &first, home.path(), "second").await;
    let second = space::start_with(&mesh, home, hosts()).await;
    // With settings the fixture is a generation, which keeps the factory code it started on
    // until it is moved to another host's.
    let mut document = configuration();
    document["plugin"] = serde_json::json!({"fixture": {"config": {"label": "kept"}}});
    document["profile"]["default"]["composer"] =
        serde_json::json!({"plugin": "fixture", "options": {"style": "quiet"}});
    write_configuration(&first, &document);
    let registered = apply(&first).await.registered().unwrap().registration.id;
    assert_eq!(caught_up(&second, &first).await.followed, registered);

    // The second node restarts on a host whose code for the fixture does not take the option.
    let home = second.stop().await;
    let second = space::start_on(&mesh, home, hosts(), b"new").await;
    let status = second.kernel.registry().status().await.unwrap();
    assert!(status.declined_alignment.is_some());

    let page = first.status().await;
    let report = runs(&page, &second);
    assert_eq!(report.followed, registered);
    assert!(report.behind.is_none());
    assert_listed_as_said(&page, &second, "second", line(report)).await;
    second.stop().await;
    first.stop().await;
}

/// A secret a node reads and cannot open is among what it says to the other node.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_secret_a_node_cannot_open_is_listed_on_the_other() {
    let provider = ScriptedProvider::new(vec![]);
    let (_mesh, first, second) = space::two_nodes(provider.clone(), provider).await;
    assert!(
        runs(&first.status().await, &second)
            .not_as_registered
            .is_empty()
    );
    let mut document = configuration();
    document["env"] = serde_json::json!({"TOKEN": {"secret": "token"}});
    write_configuration(&first, &document);
    let registered = apply(&first).await.registered().unwrap().registration.id;
    assert_eq!(caught_up(&second, &first).await.followed, registered);

    let page = first.status().await;
    let report = runs(&page, &second);
    assert!(line(report).contains("token"));
    assert_listed_as_said(&page, &second, "second", line(report)).await;
    second.stop().await;
    first.stop().await;
}

/// A node that is connected and whose host gives no report is said to have given none, at
/// once, and a node out of reach is not asked: neither is shown as it last was.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_node_that_gives_no_report_and_one_out_of_reach_are_not_known() {
    let provider = ScriptedProvider::new(vec![]);
    let (mesh, first, second) = space::two_nodes(provider.clone(), provider).await;
    let other = second.store.member().node;
    assert!(matches!(
        first.status().await.node.member.reports.get(&other),
        Some(Asked::Reported(_))
    ));

    // The second node's host stops giving its report, and its store lets go of the requests:
    // the first node does not wait out the time a report may take.
    second.reporting.shutdown().await.unwrap();
    let page = tokio::time::timeout(REPORT_WAIT / 2, first.status())
        .await
        .unwrap();
    assert_eq!(
        page.node.member.reports.get(&other),
        Some(&Asked::Unanswered)
    );
    assert!(said(&page).is_empty());
    let json = serde_json::to_value(&page).unwrap();
    let report = &json["node"]["reports"][other.to_string()];
    assert_eq!(*report, serde_json::json!({"kind": "unanswered"}));

    mesh.part(
        first.store.member().node,
        other,
        Apart::Dialing { failed: None },
    );
    let page = first.status().await;
    assert_eq!(page.node.member.reports.get(&other), None);
    assert!(said(&page).is_empty());
    second.stop().await;
    first.stop().await;
}
