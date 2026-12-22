#![expect(clippy::unwrap_used, reason = "test helpers fail by panicking")]
//! Content by address between the members of a Space: what a registration names reaches the
//! leader before the command does, and a node takes an artifact it lacks from another member.
use crate::support::{space, *};
use async_trait::async_trait;
use enco_core::*;
use enco_host::{
    SqliteStore,
    link::{Apart, Incoming, Link, LinkState, Unreached},
    membership::Applicant,
};
use enco_kernel::*;
use std::{
    collections::{BTreeMap, HashSet},
    path::Path,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

/// The first byte of a submitted command request, as the store's flat request tags define it.
const SUBMIT_REQUEST: u8 = 1;

/// A node's link as a test taps it: it counts what the node sends, can corrupt what one member
/// answers, can part the node from the leader once the leader holds an artifact, and can leave
/// what the node sends without an answer.
struct Tapped {
    inner: Arc<dyn Link>,
    sent: AtomicUsize,
    /// How many of them were submitted command requests.
    submitted: AtomicUsize,
    /// The member whose answers reach the node with their last byte flipped.
    corrupting: Option<NodeId>,
    /// The first time the leader's store holds the artifact after a request, the node is parted
    /// from the leader on the mesh.
    part_once_held: std::sync::Mutex<Option<PartOnceHeld>>,
    /// The first time the leader's store holds the artifact after a request, the handoff pauses
    /// until the driver resumes it.
    pause_once_held: std::sync::Mutex<Option<PauseOnceHeld>>,
    /// The first time the leader's store holds the artifact after a request, every subsequent
    /// request fails as unanswered.
    unanswered_once_held: std::sync::Mutex<Option<(Arc<SqliteStore>, ContentHash)>>,
    unanswered_all: AtomicBool,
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

struct PauseOnceHeld {
    leader: Arc<SqliteStore>,
    artifact: ContentHash,
    held: Arc<Notify>,
    resume: Arc<Notify>,
}

impl Tapped {
    fn over(inner: Arc<dyn Link>) -> Self {
        Self {
            inner,
            sent: AtomicUsize::new(0),
            submitted: AtomicUsize::new(0),
            corrupting: None,
            part_once_held: std::sync::Mutex::default(),
            pause_once_held: std::sync::Mutex::default(),
            unanswered_once_held: std::sync::Mutex::default(),
            unanswered_all: AtomicBool::new(false),
            unanswered: Arc::default(),
        }
    }
}

#[async_trait]
impl Link for Tapped {
    async fn request(&self, member: NodeId, request: Vec<u8>) -> Result<Vec<u8>, Unreached> {
        self.sent.fetch_add(1, Ordering::SeqCst);
        if request.first() == Some(&SUBMIT_REQUEST) {
            self.submitted.fetch_add(1, Ordering::SeqCst);
        }
        if self.unanswered_all.load(Ordering::SeqCst) {
            return Err(Unreached::Unanswered {
                reason: "the peer did not answer".into(),
            });
        }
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
            if part
                .leader
                .held_artifact(&part.artifact)
                .await
                .unwrap()
                .is_some()
            {
                let leader = part.leader.member().node;
                part.mesh
                    .part(part.node, leader, Apart::Dialing { failed: None });
            } else {
                *self.part_once_held.lock().unwrap() = Some(part);
            }
        }
        let pause = self.pause_once_held.lock().unwrap().take();
        if let Some(pause) = pause {
            if pause
                .leader
                .held_artifact(&pause.artifact)
                .await
                .unwrap()
                .is_some()
            {
                drop(pause.leader);
                pause.held.notify_one();
                pause.resume.notified().await;
            } else {
                *self.pause_once_held.lock().unwrap() = Some(pause);
            }
        }
        let unanswered_after = self.unanswered_once_held.lock().unwrap().take();
        if let Some((leader, artifact)) = unanswered_after {
            if leader.held_artifact(&artifact).await.unwrap().is_some() {
                self.unanswered_all.store(true, Ordering::SeqCst);
            } else {
                *self.unanswered_once_held.lock().unwrap() = Some((leader, artifact));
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

    async fn removed(&self) {
        self.inner.removed().await;
    }

    fn states(&self) -> BTreeMap<NodeId, LinkState> {
        self.inner.states()
    }

    fn relays(&self) -> BTreeMap<NodeId, enco_host::link::RelayState> {
        self.inner.relays()
    }

    fn unserved(&self, own: &enco_core::Member) -> enco_host::link::Unserved {
        self.inner.unserved(own)
    }

    fn relay_pass(
        &self,
        expires_at: enco_core::DateTime<enco_core::Utc>,
    ) -> enco_host::membership::RelayPass {
        self.inner.relay_pass(expires_at)
    }

    async fn relay_record(
        &self,
        url: enco_core::RelayUrl,
        current: Option<&enco_core::Relay>,
    ) -> Result<enco_core::Relay, enco_host::link::RelayCertError> {
        self.inner.relay_record(url, current).await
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
/// tree and the configuration original it names in one pass after one lacking answer.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_followers_registration_brings_the_leader_all_the_content_it_names() {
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
    let brought = registration(&store, origin, Some(original)).await;
    let submitted_before = tapped.submitted.load(Ordering::SeqCst);

    let decision = store.register(CommandId::new(), &brought).await.unwrap();
    assert_eq!(
        decision,
        RegistrationDecision::Accepted {
            registration: brought.id()
        }
    );
    // One Submit that receives Lacking, then all content brought in one pass, then one Submit that
    // is decided.
    assert_eq!(
        tapped.submitted.load(Ordering::SeqCst) - submitted_before,
        2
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
    store.close().await.unwrap();
    first.stop().await;
}

/// When the leader restarts mid-handoff and drops uncommitted artifacts it held in memory, the
/// follower re-sends what it lacks within the handoff deadline and completes the registration.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_followers_registration_completes_after_the_leader_restarts_mid_handoff() {
    let mesh = Mesh::default();
    let provider = ScriptedProvider::new(vec![]);
    let first = space::founded(&mesh, provider.clone()).await;
    let artifact = ContentHash::of(b"brought code");
    let held = Arc::new(Notify::new());
    let resume = Arc::new(Notify::new());
    let tap = |link, _| {
        let tapped = Tapped::over(link);
        *tapped.pause_once_held.lock().unwrap() = Some(PauseOnceHeld {
            leader: first.store.clone(),
            artifact,
            held: held.clone(),
            resume: resume.clone(),
        });
        Arc::new(tapped) as Arc<dyn Link>
    };
    let (_home, store) = joined(&mesh, &first, "second", tap).await;
    store.put_artifact(b"brought code").await.unwrap();
    let origin = directory(&store, artifact).await;
    let original = store.put_blob(b"# configuration").await.unwrap();
    let brought = registration(&store, origin, Some(original)).await;
    let command = CommandId::new();

    let registering = store.register(command, &brought);
    let restarting = async move {
        held.notified().await;
        let first_home = first.stop().await;
        let restarted = space::start(&mesh, first_home, provider).await;
        assert!(
            restarted
                .store
                .held_artifact(&artifact)
                .await
                .unwrap()
                .is_none()
        );
        resume.notify_one();
        restarted
    };
    let (decision, restarted) = tokio::join!(registering, restarting);
    assert_eq!(
        decision.unwrap(),
        RegistrationDecision::Accepted {
            registration: brought.id()
        }
    );
    assert_eq!(
        restarted.store.artifact(&artifact).await.unwrap(),
        b"brought code"
    );
    assert_eq!(
        restarted.store.get_blob(&original).await.unwrap(),
        b"# configuration"
    );
    store.close().await.unwrap();
    restarted.stop().await;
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
        matches!(failed, Err(enco_kernel::SubmitError::Store(StoreError::Artifact(hash))) if hash == missing),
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
        matches!(failed, Err(enco_kernel::SubmitError::Store(StoreError::Artifact(hash))) if hash == missing),
        "{failed:?}"
    );
    let origin = directory(store, held).await;
    let original = registration(store, origin, Some(missing)).await;
    let failed = store.register(CommandId::new(), &original).await;
    assert!(
        matches!(failed, Err(enco_kernel::SubmitError::Store(StoreError::Blob(hash))) if hash == missing),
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
            Err(enco_kernel::SubmitError::Store(StoreError::Backend(reason)))
                if reason.contains(&source.to_string())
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
#[tokio::test(start_paused = true)]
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
        matches!(
            failed,
            Err(enco_kernel::SubmitError::Control(
                enco_kernel::ControlError::Unavailable(_)
            ))
        ),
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

/// When remaining content puts go unanswered mid-handoff until the deadline, the command is not
/// sent again with incomplete content and settles as not taken rather than unknown.
#[tokio::test(start_paused = true)]
async fn an_unanswered_put_mid_handoff_settles_as_not_taken() {
    let mesh = Mesh::default();
    let first = space::founded(&mesh, ScriptedProvider::new(vec![])).await;
    let artifact = ContentHash::of(b"brought code");
    let tapped = Arc::new(std::sync::Mutex::new(None));
    let tap = |link, _| {
        let link = Arc::new(Tapped::over(link));
        *link.unanswered_once_held.lock().unwrap() = Some((first.store.clone(), artifact));
        *tapped.lock().unwrap() = Some(link.clone());
        link as Arc<dyn Link>
    };
    let (_home, store) = joined(&mesh, &first, "second", tap).await;
    let tapped = tapped.lock().unwrap().take().unwrap();
    store.put_artifact(b"brought code").await.unwrap();
    let origin = directory(&store, artifact).await;
    let brought = registration(&store, origin, None).await;
    let command = CommandId::new();
    let submitted_before = tapped.submitted.load(Ordering::SeqCst);

    let failed = store.register(command, &brought).await;
    assert!(
        matches!(
            &failed,
            Err(enco_kernel::SubmitError::Control(
                enco_kernel::ControlError::LeaderTookNothing {
                    leader,
                    cause: NotTaken::Lacking,
                }
            )) if leader.as_str() == "first"
        ),
        "{failed:?}"
    );
    assert_eq!(
        tapped.submitted.load(Ordering::SeqCst) - submitted_before,
        1
    );
    assert!(
        first
            .store
            .registration_decision(command)
            .await
            .unwrap()
            .is_none()
    );
    store.close().await.unwrap();
    first.stop().await;
}

/// A member whose replica stops while it brings the leader content says so at once, and hands
/// the command no more: the leader took nothing of it.
#[tokio::test(start_paused = true)]
async fn a_member_whose_replica_stops_mid_handoff_hands_the_command_no_more() {
    let mesh = Mesh::default();
    let first = space::founded(&mesh, ScriptedProvider::new(vec![])).await;
    let artifact = ContentHash::of(b"brought code");
    let held = Arc::new(Notify::new());
    let tapped = Arc::new(std::sync::Mutex::new(None));
    let tap = |link, _| {
        let link = Tapped::over(link);
        // The answer to the first put never comes: nothing resumes it.
        *link.pause_once_held.lock().unwrap() = Some(PauseOnceHeld {
            leader: first.store.clone(),
            artifact,
            held: held.clone(),
            resume: Arc::default(),
        });
        let link = Arc::new(link);
        *tapped.lock().unwrap() = Some(link.clone());
        link as Arc<dyn Link>
    };
    let (home, store) = joined(&mesh, &first, "second", tap).await;
    let tapped = tapped.lock().unwrap().take().unwrap();
    store.put_artifact(b"brought code").await.unwrap();
    let origin = directory(&store, artifact).await;
    let brought = registration(&store, origin, None).await;
    let registered = first.store.control_plane().await.unwrap().registration;
    let registering = tokio::spawn({
        let store = store.clone();
        async move { store.register(CommandId::new(), &brought).await }
    });
    held.notified().await;
    let handed = tapped.submitted.load(Ordering::SeqCst);

    // The member fails to apply something else the Space decides meanwhile.
    let db = rusqlite::Connection::open(space::paths(home.path()).db).unwrap();
    db.execute_batch("CREATE TRIGGER reject_secret BEFORE INSERT ON secrets BEGIN SELECT RAISE(FAIL, 'secrets unavailable'); END").unwrap();
    let value = SecretValue::new("value".into()).unwrap();
    let name = "token".parse().unwrap();
    let set = first.vault.set(name, value, SecretScope::Space);
    set.await.unwrap();

    let failed = registering.await.unwrap();
    assert!(
        matches!(
            &failed,
            Err(SubmitError::Control(ControlError::Unavailable(
                Unavailable::Stopped { reason }
            ))) if reason.contains("secrets unavailable")
        ),
        "{failed:?}"
    );
    assert_eq!(tapped.submitted.load(Ordering::SeqCst), handed);
    let control = first.store.control_plane().await.unwrap();
    assert_eq!(control.registration, registered);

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

    let fetched = second
        .store
        .fetch_artifact(&artifact, FetchWait::ForUnreached)
        .await
        .unwrap();
    assert_eq!(fetched, b"only there");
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

    let fetched = store
        .fetch_artifact(&artifact, FetchWait::ForUnreached)
        .await
        .unwrap();
    assert_eq!(fetched, b"held here");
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
    assert_eq!(
        second
            .fetch_artifact(&both, FetchWait::ForUnreached)
            .await
            .unwrap(),
        b"held by both"
    );
    assert_eq!(second.artifact(&both).await.unwrap(), b"held by both");

    let corrupted = corrupting.put_artifact(b"held by one").await.unwrap();
    let failed = second
        .fetch_artifact(&corrupted, FetchWait::ForUnreached)
        .await;
    assert!(
        matches!(
            &failed,
            Err(enco_kernel::FetchError::Unobtained(enco_kernel::Unobtained {
                kind: enco_kernel::ContentKind::Artifact,
                hash,
                unreached,
            })) if *hash == corrupted && unreached.is_empty()
        ),
        "{failed:?}"
    );
    assert!(second.held_artifact(&corrupted).await.unwrap().is_none());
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
        Apart::Dialing { failed: None },
    );

    let failed = second
        .store
        .fetch_artifact(&artifact, FetchWait::ForUnreached)
        .await;
    assert!(
        matches!(
            &failed,
            Err(enco_kernel::FetchError::Unobtained(enco_kernel::Unobtained {
                kind: enco_kernel::ContentKind::Artifact,
                hash,
                unreached,
            })) if *hash == artifact && unreached.iter().map(NodeName::as_str).eq(["first"])
        ),
        "{failed:?}"
    );
    second.stop().await;
    first.stop().await;
}

/// A node whose active reference loses its local artifact file heals it from another member at
/// startup and keeps running the generation as registered.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_missing_running_artifact_is_healed_from_another_member_at_startup() {
    let provider = ScriptedProvider::new(vec![]);
    let (mesh, first, second) = space::two_nodes(provider.clone(), provider.clone()).await;
    let custom = b"custom code";
    for node in [&first, &second] {
        node.runtime
            .insert(custom, fixture(provider.clone(), provider.clone()));
    }
    let registered = source_fixture(
        first.root(),
        &first.store,
        &first.development,
        first.kernel.registry(),
        "custom",
        custom,
    )
    .await;
    let artifact = registered.generations[0].artifact().unwrap();
    let status = space::caught_up(&second, &first).await;
    assert_eq!(status.followed, registered.registration.id);

    let second_runtime = second.runtime.clone();
    let second_home = second.stop().await;
    std::fs::remove_file(
        second_home
            .path()
            .join("artifacts")
            .join(format!("{artifact}.wasm")),
    )
    .unwrap();

    let second = space::start_with(&mesh, second_home, second_runtime).await;
    assert_eq!(second.store.artifact(&artifact).await.unwrap(), custom);
    let status = second.kernel.registry().status().await.unwrap();
    let plugin = status
        .plugins
        .iter()
        .find(|plugin| plugin.name.as_str() == "custom")
        .unwrap();
    assert!(matches!(
        &plugin.running,
        Running::Serving { activation, .. } if activation.artifact == artifact
    ));
    second.stop().await;
    first.stop().await;
}
