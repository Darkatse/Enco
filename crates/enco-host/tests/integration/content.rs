#![expect(clippy::unwrap_used, reason = "test helpers fail by panicking")]
//! Content by address between the members of a Space: what a registration names reaches the
//! leader before the command does, and a node takes an artifact it lacks from another member.
use crate::support::{space, *};
use async_trait::async_trait;
use enco_core::*;
use enco_host::{
    SqliteStore,
    link::{Incoming, Link, LinkStanding, Unreached},
    tickets::Applicant,
};
use enco_kernel::*;
use std::{
    collections::{BTreeMap, HashSet},
    path::Path,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

/// A node's link as a test taps it: it counts what the node sends, can corrupt what one member
/// answers, can part the node from the leader once the leader holds an artifact, and can leave
/// what the node sends without an answer.
struct Tapped {
    inner: Arc<dyn Link>,
    sent: AtomicUsize,
    /// The member whose answers reach the node with their last byte flipped.
    corrupting: Option<NodeId>,
    /// The first time the leader's store holds the artifact after a request, the node is parted
    /// from the leader on the mesh.
    part_once_held: std::sync::Mutex<Option<PartOnceHeld>>,
    unanswered: Arc<Unanswered>,
}

/// Each request the node sends that carries the address `naming` is announced on `asked` and
/// never answered.
#[derive(Default)]
struct Unanswered {
    naming: OnceLock<String>,
    asked: Notify,
}

struct PartOnceHeld {
    mesh: Mesh,
    node: NodeId,
    leader: Arc<SqliteStore>,
    artifact: ContentHash,
}

impl Tapped {
    fn over(inner: Arc<dyn Link>) -> Self {
        Self {
            inner,
            sent: AtomicUsize::new(0),
            corrupting: None,
            part_once_held: std::sync::Mutex::default(),
            unanswered: Arc::default(),
        }
    }
}

#[async_trait]
impl Link for Tapped {
    async fn request(&self, member: NodeId, request: Vec<u8>) -> Result<Vec<u8>, Unreached> {
        self.sent.fetch_add(1, Ordering::SeqCst);
        if let Some(address) = self.unanswered.naming.get()
            && request
                .windows(address.len())
                .any(|part| part == address.as_bytes())
        {
            self.unanswered.asked.notify_one();
            std::future::pending::<()>().await;
        }
        let mut answer = self.inner.request(member, request).await;
        if self.corrupting == Some(member)
            && let Ok(Some(last)) = answer.as_mut().map(|answer| answer.last_mut())
        {
            *last ^= 1;
        }
        let part = self.part_once_held.lock().unwrap().take();
        if let Some(part) = part {
            if part.leader.artifact(&part.artifact).await.is_ok() {
                let leader = part.leader.member().node;
                part.mesh
                    .part(part.node, leader, LinkStanding::Dialing { failed: None });
            } else {
                *self.part_once_held.lock().unwrap() = Some(part);
            }
        }
        answer
    }

    async fn incoming(&self) -> Option<Incoming> {
        self.inner.incoming().await
    }

    async fn applicant(&self) -> Option<Applicant> {
        self.inner.applicant().await
    }

    fn standings(&self) -> BTreeMap<NodeId, LinkStanding> {
        self.inner.standings()
    }
}

/// Join a node in a new home to `founder`'s Space and serve its store over the link `tap`
/// makes of its mesh link; the home, which must outlive the store.
async fn joined(
    mesh: &Mesh,
    founder: &space::Node,
    name: &str,
    tap: impl FnOnce(Arc<dyn Link>, NodeId) -> Arc<dyn Link>,
) -> (tempfile::TempDir, Arc<SqliteStore>) {
    let home = tempfile::tempdir().unwrap();
    space::join(mesh, founder, home.path(), name).await;
    let store = serve(mesh, home.path(), tap).await;
    (home, store)
}

async fn serve(
    mesh: &Mesh,
    root: &Path,
    tap: impl FnOnce(Arc<dyn Link>, NodeId) -> Arc<dyn Link>,
) -> Arc<SqliteStore> {
    let opened = SqliteStore::open(space::paths(root)).await.unwrap();
    let node = opened.member().node;
    let link = tap(mesh.link(node), node);
    Arc::new(opened.serve(link, root.join("workspace")).await.unwrap())
}

fn untapped(link: Arc<dyn Link>, _: NodeId) -> Arc<dyn Link> {
    link
}

/// The number the next registration of the Space carries, as `store` has applied it.
async fn next(store: &SqliteStore) -> RegistrationId {
    let latest = store.control_plane().await.unwrap().registration;
    RegistrationId(latest.map_or(1, |latest| latest.0 + 1))
}

/// A registration of `store`'s node, numbered next, that brings one generation from `origin`
/// for a new plugin, and the configuration original `original` when given.
async fn registration(
    store: &SqliteStore,
    origin: Origin,
    original: Option<ContentHash>,
) -> Registration {
    let id = next(store).await;
    let plugin = PluginId::new();
    let record = RegistrationRecord {
        id,
        node: store.member().node,
        initiator: Initiator::Owner { reason: None },
        names: [(
            plugin,
            RegisteredName {
                name: Some("brought".parse().unwrap()),
            },
        )]
        .into(),
        code: [(plugin, RegisteredCode::Generation)].into(),
        created_at: chrono::Utc::now(),
    };
    let generation = GenerationRecord {
        id: GenerationId {
            registration: id,
            plugin,
        },
        settings: PluginSettings::default(),
        origin,
    };
    let configuration = original.map(|source| ConfigGeneration {
        registration: id,
        source,
        document: configuration(),
    });
    Registration::new(record, vec![generation], configuration, Default::default()).unwrap()
}

/// The code at `artifact` built from a source tree of one file, which `store` holds.
async fn directory(store: &SqliteStore, artifact: ContentHash) -> Origin {
    Origin::Directory {
        source: source_tree(store, b"fn main() {}").await,
        sdk: ContentHash::of(b"sdk"),
        artifact,
    }
}

/// A registration a follower offers brings the leader the artifact, every file of the source
/// tree and the configuration original it names; the tree's files only once the manifest is
/// there.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_followers_registration_brings_the_leader_all_the_content_it_names() {
    let provider = ScriptedProvider::new(vec![]);
    let (_mesh, first, second) = space::two_nodes(provider.clone(), provider).await;
    let store = &second.store;
    let artifact = store.put_artifact(b"brought code").await.unwrap();
    let files = [b"first file" as &[u8], b"second file"];
    let mut listed = Vec::new();
    for (path, bytes) in ["a.rs", "b.rs"].into_iter().zip(files) {
        listed.push((path.parse().unwrap(), store.put_blob(bytes).await.unwrap()));
    }
    let manifest: enco_host::Manifest = listed.into_iter().collect();
    let source = store.put_blob(&manifest.encode()).await.unwrap();
    let original = store.put_blob(b"# the configuration").await.unwrap();
    let origin = Origin::Directory {
        source,
        sdk: ContentHash::of(b"sdk"),
        artifact,
    };
    let brought = registration(store, origin, Some(original)).await;

    let decision = store.register(CommandId::new(), &brought).await.unwrap();
    assert_eq!(
        decision,
        RegistrationDecision::Accepted {
            registration: brought.id()
        }
    );
    let leader = &first.store;
    assert_eq!(leader.artifact(&artifact).await.unwrap(), b"brought code");
    assert_eq!(
        leader.get_blob(&original).await.unwrap(),
        b"# the configuration"
    );
    let decoded = enco_host::Manifest::decode(&leader.get_blob(&source).await.unwrap()).unwrap();
    let mut held = Vec::new();
    for hash in decoded.addresses() {
        held.push(leader.get_blob(&hash).await.unwrap());
    }
    assert_eq!(held, files);
    second.stop().await;
    first.stop().await;
}

/// A follower that does not hold an artifact its registration names fails at once, and the
/// Space registers nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_registration_naming_an_artifact_the_follower_lacks_fails_there() {
    let provider = ScriptedProvider::new(vec![]);
    let (_mesh, first, second) = space::two_nodes(provider.clone(), provider).await;
    let missing = ContentHash::of(b"never stored");
    let origin = directory(&second.store, missing).await;
    let brought = registration(&second.store, origin, None).await;
    let command = CommandId::new();

    let failed = second.store.register(command, &brought).await;
    assert!(
        matches!(failed, Err(StoreError::Artifact(hash)) if hash == missing),
        "{failed:?}"
    );
    for store in [&first.store, &second.store] {
        assert!(
            store
                .registration_decision(command)
                .await
                .unwrap()
                .is_none()
        );
    }
    second.stop().await;
    first.stop().await;
}

/// The leader writes no registration of its own whose content it lacks: an artifact or a
/// configuration original, each failing as what it is.
#[tokio::test]
async fn the_leader_writes_no_registration_of_its_own_whose_content_it_lacks() {
    let mesh = Mesh::default();
    let first = space::founded(&mesh, ScriptedProvider::new(vec![])).await;
    let store = &first.store;
    let held = store.put_artifact(b"held").await.unwrap();
    let missing = ContentHash::of(b"never stored");
    let applied = store.control_plane().await.unwrap().applied;

    let origin = directory(store, missing).await;
    let artifact = registration(store, origin, None).await;
    let failed = store.register(CommandId::new(), &artifact).await;
    assert!(
        matches!(failed, Err(StoreError::Artifact(hash)) if hash == missing),
        "{failed:?}"
    );
    let origin = directory(store, held).await;
    let original = registration(store, origin, Some(missing)).await;
    let failed = store.register(CommandId::new(), &original).await;
    assert!(
        matches!(failed, Err(StoreError::Blob(hash)) if hash == missing),
        "{failed:?}"
    );
    assert_eq!(store.control_plane().await.unwrap().applied, applied);
    first.stop().await;
}

/// A manifest whose keys are not canonical relative paths is refused at admission before any
/// command enters the control plane, whether offered on the leader or from a follower.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_manifest_with_a_non_canonical_path_is_refused_at_admission() {
    let provider = ScriptedProvider::new(vec![]);
    let (_mesh, first, second) = space::two_nodes(provider.clone(), provider).await;
    let applied = first.store.control_plane().await.unwrap().applied;

    for proposer in [&first.store, &second.store] {
        let artifact = proposer.put_artifact(b"code").await.unwrap();
        let file = proposer.put_blob(b"fn escape() {}").await.unwrap();
        let malformed = serde_json::json!({ "../escape.rs": file.to_string() }).to_string();
        let source = proposer.put_blob(malformed.as_bytes()).await.unwrap();
        let origin = Origin::Directory {
            source,
            sdk: ContentHash::of(b"sdk"),
            artifact,
        };
        let bad = registration(proposer, origin, None).await;
        let command = CommandId::new();
        assert!(matches!(
            proposer.register(command, &bad).await,
            Err(StoreError::Backend(reason)) if reason.contains(&source.to_string())
        ));
        assert!(
            first
                .store
                .registration_decision(command)
                .await
                .unwrap()
                .is_none()
        );
    }
    assert_eq!(first.store.control_plane().await.unwrap().applied, applied);
    second.stop().await;
    first.stop().await;
}

/// An artifact the leader took for a command is kept from cleanup while the command is not
/// decided, and is let go once the command is rejected.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn what_the_leader_took_for_an_undecided_command_outlives_cleanup_until_it_is_decided() {
    let mesh = Mesh::default();
    let first = space::founded(&mesh, ScriptedProvider::new(vec![])).await;
    let artifact = ContentHash::of(b"brought code");
    let tap = |link, node| {
        let tapped = Tapped::over(link);
        *tapped.part_once_held.lock().unwrap() = Some(PartOnceHeld {
            mesh: mesh.clone(),
            node,
            leader: first.store.clone(),
            artifact,
        });
        Arc::new(tapped) as Arc<dyn Link>
    };
    let (_home, store) = joined(&mesh, &first, "second", tap).await;
    store.put_artifact(b"brought code").await.unwrap();
    let origin = directory(&store, artifact).await;
    let brought = registration(&store, origin, None).await;
    let command = CommandId::new();

    // The follower is parted from the leader once the leader holds the artifact, before the
    // command is handed again.
    let failed = store.register(command, &brought).await;
    assert!(
        matches!(failed, Err(StoreError::ControlPlaneUnavailable(_))),
        "{failed:?}"
    );
    let leader = &first.store;
    assert!(
        leader
            .registration_decision(command)
            .await
            .unwrap()
            .is_none()
    );
    leader.retain_artifacts(&HashSet::new()).await.unwrap();
    assert_eq!(leader.artifact(&artifact).await.unwrap(), b"brought code");

    // Another registration takes the number, so the command is rejected once it is handed
    // again: what was kept for it is let go.
    let taken = configuration_registration(
        leader,
        leader.member().node,
        next_registration(leader).await,
        Initiator::Owner { reason: None },
        configuration(),
    )
    .await;
    leader.register(CommandId::new(), &taken).await.unwrap();
    mesh.mend(store.member().node, leader.member().node);
    assert!(matches!(
        store.register(command, &brought).await.unwrap(),
        RegistrationDecision::NotNext
    ));
    leader.retain_artifacts(&HashSet::new()).await.unwrap();
    assert!(matches!(
        leader.artifact(&artifact).await,
        Err(StoreError::Artifact(_))
    ));
    store.close().await.unwrap();
    first.stop().await;
}

/// A try to catch up that waits for an artifact no member gives ends when it is told to stop,
/// and has moved nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_try_that_waits_for_an_artifact_ends_when_it_is_told_to_stop() {
    let mesh = Mesh::default();
    let provider = ScriptedProvider::new(vec![]);
    let first = space::founded(&mesh, provider.clone()).await;
    let unanswered = Arc::new(Unanswered::default());
    let tap = |link, _| {
        let mut tapped = Tapped::over(link);
        tapped.unanswered = unanswered.clone();
        Arc::new(tapped) as Arc<dyn Link>
    };
    let (home, store) = joined(&mesh, &first, "second", tap).await;
    let runtime = factory_runtime(fixture(provider.clone(), provider.clone()));
    let deps = registry_deps(store.clone(), runtime, FACTORY_BYTES);
    let (development, registry) =
        open_home(home.path(), store.clone(), deps, configuration()).await;
    let before = registry.status().await.unwrap().followed;

    // The first node registers a plugin whose bytes the second lacks, and what the second asks
    // for them is never answered.
    first
        .runtime
        .insert(b"custom code", fixture(provider.clone(), provider));
    let registered = source_fixture(
        first.root(),
        &first.store,
        &first.development,
        first.kernel.registry(),
        "custom",
        b"custom code",
    )
    .await;
    let latest = Some(registered.registration.id);
    let reached = async {
        let mut applied = store.applied();
        loop {
            applied.borrow_and_update();
            if store.control_plane().await.unwrap().registration == latest {
                return;
            }
            applied.changed().await.unwrap();
        }
    };
    tokio::time::timeout(space::PATIENCE, reached)
        .await
        .unwrap();
    let artifact = registered.generations[0].artifact().unwrap();
    unanswered.naming.set(artifact.to_string()).unwrap();

    let stop = CancellationToken::new();
    let stopping = async {
        unanswered.asked.notified().await;
        stop.cancel();
    };
    let (ended, ()) = tokio::join!(registry.catch_up(&stop), stopping);
    assert!(matches!(ended, Err(RegistryError::Stopped)), "{ended:?}");
    let status = registry.status().await.unwrap();
    assert_eq!(status.followed, before);
    assert!(status.behind.is_none());
    registry.shutdown().await.unwrap();
    drop((development, registry));
    store.close().await.unwrap();
    first.stop().await;
}

/// A node takes an artifact it lacks from the member that holds it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_node_fetches_an_artifact_another_member_holds() {
    let provider = ScriptedProvider::new(vec![]);
    let (_mesh, first, second) = space::two_nodes(provider.clone(), provider).await;
    let artifact = first.store.put_artifact(b"only there").await.unwrap();

    second.store.fetch_artifacts(&[artifact]).await.unwrap();
    assert_eq!(
        second.store.artifact(&artifact).await.unwrap(),
        b"only there"
    );
    second.stop().await;
    first.stop().await;
}

/// A node asks no one for an artifact it holds.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_node_asks_no_one_for_an_artifact_it_holds() {
    let mesh = Mesh::default();
    let first = space::founded(&mesh, ScriptedProvider::new(vec![])).await;
    let tapped = Arc::new(std::sync::Mutex::new(None));
    let tap = |link, _| {
        let link = Arc::new(Tapped::over(link));
        *tapped.lock().unwrap() = Some(link.clone());
        link as Arc<dyn Link>
    };
    let (_home, store) = joined(&mesh, &first, "second", tap).await;
    let tapped = tapped.lock().unwrap().take().unwrap();
    let artifact = store.put_artifact(b"held here").await.unwrap();
    let sent = tapped.sent.load(Ordering::SeqCst);

    store.fetch_artifacts(&[artifact]).await.unwrap();
    assert_eq!(tapped.sent.load(Ordering::SeqCst), sent);
    store.close().await.unwrap();
    first.stop().await;
}

/// A member that answers with other bytes than the artifact's is passed over for the next one,
/// and what it gave is never written; when no member that answered holds the artifact, the
/// fetch fails at once.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_member_that_gives_other_bytes_is_passed_over() {
    let mesh = Mesh::default();
    let first = space::founded(&mesh, ScriptedProvider::new(vec![])).await;
    let (_third_home, third) = joined(&mesh, &first, "third", untapped).await;
    let second_home = tempfile::tempdir().unwrap();
    space::join(&mesh, &first, second_home.path(), "second").await;
    // The members are asked in the order of their identities: the first one asked corrupts.
    let corrupting = if first.store.member().node < third.member().node {
        &first.store
    } else {
        &third
    };
    let tap = |link, _| {
        let mut tapped = Tapped::over(link);
        tapped.corrupting = Some(corrupting.member().node);
        Arc::new(tapped) as Arc<dyn Link>
    };
    // The second node joined after the third, so it knows both other members.
    let second = serve(&mesh, second_home.path(), tap).await;

    let both = first.store.put_artifact(b"held by both").await.unwrap();
    third.put_artifact(b"held by both").await.unwrap();
    second.fetch_artifacts(&[both]).await.unwrap();
    assert_eq!(second.artifact(&both).await.unwrap(), b"held by both");

    let corrupted = corrupting.put_artifact(b"held by one").await.unwrap();
    let failed = second.fetch_artifacts(&[corrupted]).await;
    assert!(
        matches!(&failed, Err(StoreError::ArtifactUnobtained { artifact, unreached })
            if *artifact == corrupted && unreached.is_empty()),
        "{failed:?}"
    );
    assert!(matches!(
        second.artifact(&corrupted).await,
        Err(StoreError::Artifact(_))
    ));
    for store in [&second, &third] {
        store.close().await.unwrap();
    }
    first.stop().await;
}

/// While no member that holds an artifact is reached, the fetch asks again until its deadline,
/// then fails naming the members it did not reach.
#[tokio::test(start_paused = true)]
async fn a_fetch_that_reaches_no_holder_fails_naming_who_was_apart() {
    let provider = ScriptedProvider::new(vec![]);
    let (mesh, first, second) = space::two_nodes(provider.clone(), provider).await;
    let artifact = first.store.put_artifact(b"out of reach").await.unwrap();
    mesh.part(
        second.store.member().node,
        first.store.member().node,
        LinkStanding::Dialing { failed: None },
    );

    let failed = second.store.fetch_artifacts(&[artifact]).await;
    assert!(
        matches!(&failed, Err(StoreError::ArtifactUnobtained { artifact: lacked, unreached })
            if *lacked == artifact && unreached.iter().map(NodeName::as_str).eq(["first"])),
        "{failed:?}"
    );
    second.stop().await;
    first.stop().await;
}
