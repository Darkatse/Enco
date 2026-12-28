//! A witness beside a full node: it holds the control plane and nothing else, nothing is asked of
//! it that only a full node can do, and whoever names it as a place to work is told why it is none.
#![expect(clippy::unwrap_used, reason = "test helpers fail by panicking")]
use crate::support::{
    space::{self, PATIENCE, apply, write_configuration},
    *,
};
use enco_core::*;
use enco_host::{
    Following, FullNodeStore, SpaceStore,
    status::{Asked, WitnessStatus, give_reports},
};
use enco_kernel::*;
use rusqlite::Connection;
use std::{path::Path, sync::Arc};
use tempfile::TempDir;

/// A Space founded by a full node, `first`, with a secret and a root, and then joined by a witness.
async fn with_witness() -> (Mesh, space::Node, TempDir) {
    let mesh = Mesh::default();
    let first = space::founded(&mesh, ScriptedProvider::new(vec![])).await;
    let value = SecretValue::new("a value".into()).unwrap();
    let set = first
        .vault
        .set("token".parse().unwrap(), value, Scope::Space);
    set.await.unwrap();
    first.kernel.open_session("main").await.unwrap();
    let home = tempfile::tempdir().unwrap();
    space::join_as_witness(&mesh, &first, home.path(), "witness").await;
    (mesh, first, home)
}

/// A witness that serves, as `enco serve` composes one.
struct Witness {
    link: Arc<MeshLink>,
    space: Arc<SpaceStore>,
    reporting: Following,
}

impl Witness {
    async fn start(mesh: &Mesh, home: &Path) -> Self {
        let opened = SpaceStore::open(space::paths(home)).await.unwrap();
        let link = mesh.link(opened.member().node);
        let space = opened.serve(link.clone(), runtime_clock()).await.unwrap();
        let reporting = give_reports(space.clone(), None, machine());
        Self {
            link,
            space,
            reporting,
        }
    }

    async fn stop(self) {
        self.reporting.shutdown().await.unwrap();
        self.link.close().await;
        self.space.close().await.unwrap();
    }
}

/// How many rows `table` of the store at `home` has.
fn rows(home: &Path, table: &str) -> i64 {
    let database = Connection::open(space::paths(home).db).unwrap();
    let count = format!("SELECT count(*) FROM {table}");
    database.query_row(&count, [], |row| row.get(0)).unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_witness_holds_the_control_plane_and_nothing_else() {
    let (mesh, first, home) = with_witness().await;
    let witness = Witness::start(&mesh, home.path()).await;

    // What is decided from now on reaches it, and a value set now is not sealed to it either.
    let value = SecretValue::new("another".into()).unwrap();
    let set = first
        .vault
        .set("token".parse().unwrap(), value, Scope::Space);
    set.await.unwrap();
    first.kernel.open_session("notes").await.unwrap();
    let latest = first.store.space().control_plane().await.unwrap();
    let caught_up = async {
        while rows(home.path(), "root_directory") < 2 {
            tokio::task::yield_now().await;
        }
    };
    tokio::time::timeout(PATIENCE, caught_up).await.unwrap();
    assert_eq!(witness.space.control_plane().await.unwrap(), latest);
    for table in ["sessions", "log", "tree_commits", "inbox", "connections"] {
        assert_eq!(rows(home.path(), table), 0, "{table}");
    }
    let database = Connection::open(space::paths(home.path()).db).unwrap();
    let recipients = "SELECT member FROM secret_recipients";
    let recipient: String = database
        .query_row(recipients, [], |row| row.get(0))
        .unwrap();
    assert_eq!(recipient, first.store.member().node.to_string());
    let refused = FullNodeStore::over(witness.space.clone(), home.path().join("workspace")).await;
    assert!(refused.is_err());

    // It reports that it runs nothing, and each side lists the other for what it is.
    let page = first.status().await;
    let node = witness.space.member().node;
    let Some(Asked::Reported(report)) = page.node.member.reports.get(&node) else {
        panic!("the witness gave a report: {:?}", page.node.member.reports);
    };
    assert_eq!(report.runs, None);
    let line = format!(
        "- `witness` · only votes · declares `127.0.0.1:21000` · connected · {}\n",
        machine()
    );
    let document = page.document(None);
    assert!(document.contains(&line), "{document}");
    let host = &page.node.member.host;
    let status = WitnessStatus::read(host, &witness.space).await.unwrap();
    let document = status.document(Tz::UTC);
    assert!(document.contains("Nothing needs attention."), "{document}");
    assert!(
        document.contains("- `witness` (this node) · only votes"),
        "{document}"
    );
    assert!(document.contains("- `first` · declares"), "{document}");

    // Removed, it leaves no secret for the owner to replace.
    let removed = first.membership.remove(&"witness".parse().unwrap()).await;
    assert_eq!(removed.unwrap().knows, []);
    witness.stop().await;
    first.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn nothing_is_to_work_on_a_witness() {
    let (_mesh, first, _home) = with_witness().await;
    let main = first.kernel.find_session("main").await.unwrap();
    let to = "witness".parse().unwrap();
    let refused = first.kernel.roam(&main, &to, EventId::new()).await;
    assert_eq!(
        refused.unwrap_err().to_string(),
        "`witness` only votes, so no Session can go there; the nodes to choose from are `first`"
    );

    let mut document = configuration();
    document["endpoint"]["reply"]["nodes"] = serde_json::json!(["first", "witness", "nowhere"]);
    write_configuration(&first, &document);
    let owner = Initiator::Owner { reason: None };
    let never = tokio_util::sync::CancellationToken::new();
    let registry = first.kernel.registry();
    let refused = first.development.apply(registry, owner, &never).await;
    let refused = refused.err().unwrap().to_string();
    let reason = "nodes names witness (only votes), nowhere (unknown to this Space); the nodes to choose from are first";
    assert!(refused.contains(reason), "{refused}");
    document["endpoint"]["reply"]["nodes"] = serde_json::json!(["first"]);
    write_configuration(&first, &document);
    apply(&first).await;
    first.stop().await;
}

/// The witness is not running. It holds no content anyway, so a read that waits for the nodes it
/// could not ask does not wait for it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn content_is_not_waited_for_from_a_witness() {
    let (_mesh, first, _home) = with_witness().await;
    let nowhere = ContentHash::of(b"held by no node");
    let read = first.store.fetch_blob(&nowhere, FetchWait::ForUnreached);
    let Err(FetchError::Unobtained(unobtained)) = read.await else {
        panic!("no node holds the content");
    };
    assert_eq!(unobtained.unreached, []);
    first.stop().await;
}
