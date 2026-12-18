//! Which change wins when another commit lands while a generation is still loading.
use super::{active, active_activation, fault, loaded, open, promote, register_source};
use crate::support::*;
use async_trait::async_trait;
use enco_core::*;
use enco_host::*;
use enco_kernel::*;
use std::sync::{Arc, Mutex};
use tokio::sync::Notify;

struct PausedLoad {
    runtime: Arc<ScriptedRuntime>,
    pause: Mutex<Option<ContentHash>>,
    unavailable: Mutex<Option<ContentHash>>,
    entered: Notify,
    resume: Notify,
}

#[async_trait]
impl Runtime for PausedLoad {
    async fn load(&self, artifact: &[u8], config: &PluginSettings) -> Result<Loaded, LoadError> {
        if self.unavailable.lock().unwrap().as_ref() == Some(&ContentHash::of(artifact)) {
            return Err(LoadError::Component(
                "temporarily unavailable adapter".into(),
            ));
        }
        let result = self.runtime.load(artifact, config).await;
        let pause = self
            .pause
            .lock()
            .unwrap()
            .take_if(|hash| *hash == ContentHash::of(artifact))
            .is_some();
        if pause {
            self.entered.notify_one();
            self.resume.notified().await;
        }
        result
    }
}

#[tokio::test]
async fn registration_cannot_overwrite_a_rollback_committed_during_loading() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(open_store(dir.path()).await);
    let scripted = Arc::new(ScriptedRuntime::default());
    for bytes in [FACTORY_BYTES, b"one", b"two", b"three"] {
        scripted.insert(bytes, loaded(ScriptedProvider::new(vec![])));
    }
    let runtime = Arc::new(PausedLoad {
        runtime: scripted,
        pause: Mutex::new(None),
        unavailable: Mutex::new(None),
        entered: Notify::new(),
        resume: Notify::new(),
    });
    let registry = open(&store, runtime.clone()).await;
    let one = register_source(&registry, "fixture", b"one").await;
    promote(&registry, one.id).await;
    let two = register_source(&registry, "fixture", b"two").await;
    promote(&registry, two.id).await;
    *runtime.pause.lock().unwrap() = Some(ContentHash::of(b"three"));
    let registering = submit(&registry, source_request("fixture", b"three"));
    let rollback = async {
        runtime.entered.notified().await;
        registry.rollback().await.unwrap();
        runtime.resume.notify_one();
    };
    let (result, ()) = tokio::join!(registering, rollback);
    assert!(matches!(result, Err(RegistryError::Conflict(_))));
    // Only `one` and `two` were accepted; the conflicting registration brought nothing.
    assert_eq!(store.registry().await.unwrap().intent.generations.len(), 2);
    assert_eq!(active(&registry).await, CodeRef::from(named(one.id)));
}

#[tokio::test]
async fn a_registration_another_proposer_beat_registers_nothing_and_the_node_follows_the_winner() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(open_store(dir.path()).await);
    let scripted = Arc::new(ScriptedRuntime::default());
    for bytes in [FACTORY_BYTES, b"one", b"winner", b"late"] {
        scripted.insert(bytes, loaded(ScriptedProvider::new(vec![])));
    }
    let runtime = Arc::new(PausedLoad {
        runtime: scripted,
        pause: Mutex::new(None),
        unavailable: Mutex::new(None),
        entered: Notify::new(),
        resume: Notify::new(),
    });
    let registry = open(&store, runtime.clone()).await;
    let one = register_source(&registry, "fixture", b"one").await;
    *runtime.pause.lock().unwrap() = Some(ContentHash::of(b"late"));
    let registering = submit(&registry, source_request("fixture", b"late"));
    // While it loads, another proposer registers code for the plugin on the same latest
    // registration, having put its artifact where this node finds it.
    let winner = GenerationRecord {
        id: GenerationId {
            registration: next_registration(&store).await,
            plugin: one.id.plugin,
        },
        settings: PluginSettings::default(),
        origin: with_artifact(&one.origin, ContentHash::of(b"winner")).unwrap(),
    };
    let record = RegistrationRecord {
        id: winner.id.registration,
        node: store.member().node,
        initiator: Initiator::Owner { reason: None },
        names: Default::default(),
        code: [(winner.id.plugin, RegisteredCode::Generation)].into(),
        created_at: chrono::Utc::now(),
    };
    let registration =
        Registration::new(record, vec![winner.clone()], None, Default::default()).unwrap();
    let winning = async {
        runtime.entered.notified().await;
        store.put_artifact(b"winner").await.unwrap();
        let decision = store.register(CommandId::new(), &registration).await;
        assert!(matches!(
            decision.unwrap(),
            RegistrationDecision::Accepted { .. }
        ));
        runtime.resume.notify_one();
    };
    let (result, ()) = tokio::join!(registering, winning);
    // The control plane accepts one registration for a number. The other brought nothing, and
    // releasing its artifact leaves the winner's, which the node has yet to follow.
    assert!(matches!(result, Err(RegistryError::Conflict(_))));
    assert!(matches!(
        store.artifact(&ContentHash::of(b"late")).await,
        Err(StoreError::Artifact(_))
    ));
    assert_eq!(active(&registry).await, CodeRef::from(named(one.id)));
    // The node follows the winner before it plans its next registration, which the stale
    // baseline of this request then fails.
    let stale = RegistrationRequest {
        instructions: Default::default(),
        base: Some(one.id.registration),
        ..source_request("fixture", b"late")
    };
    assert!(matches!(
        registry.register(stale).await,
        Err(RegistryError::Conflict(_))
    ));
    assert_eq!(active(&registry).await, CodeRef::from(named(winner.id)));
    let late = register_source(&registry, "fixture", b"late").await;
    assert_eq!(late.id.registration.0, winner.id.registration.0 + 1);
}

#[tokio::test]
async fn a_catch_up_that_followed_and_could_not_load_is_finished_by_the_next_one() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(open_store(dir.path()).await);
    let scripted = Arc::new(ScriptedRuntime::default());
    for bytes in [FACTORY_BYTES, b"one", b"other"] {
        scripted.insert(bytes, loaded(ScriptedProvider::new(vec![])));
    }
    let registry = open(&store, scripted).await;
    let one = register_source(&registry, "fixture", b"one").await;
    // Another proposer registers code for the plugin; this node cannot read its artifact yet.
    let other = GenerationRecord {
        id: GenerationId {
            registration: next_registration(&store).await,
            plugin: one.id.plugin,
        },
        settings: PluginSettings::default(),
        origin: with_artifact(&one.origin, store.put_artifact(b"other").await.unwrap()).unwrap(),
    };
    let record = RegistrationRecord {
        id: other.id.registration,
        node: store.member().node,
        initiator: Initiator::Owner { reason: None },
        names: Default::default(),
        code: [(other.id.plugin, RegisteredCode::Generation)].into(),
        created_at: chrono::Utc::now(),
    };
    let registration =
        Registration::new(record, vec![other.clone()], None, Default::default()).unwrap();
    store
        .register(CommandId::new(), &registration)
        .await
        .unwrap();
    let artifact = dir
        .path()
        .join("artifacts")
        .join(format!("{}.wasm", other.artifact().unwrap()));
    std::fs::remove_file(&artifact).unwrap();
    std::fs::create_dir(&artifact).unwrap();
    // The node writes that it follows the registration, and then fails to load its code.
    assert!(registry.baseline().await.is_err());
    assert!(store.unfollowed().await.unwrap().is_empty());
    let runs_loaded = |registry: &Registry| {
        registry
            .view()
            .exports
            .active()
            .all(|active| active.loaded.is_ok())
    };
    // The view moved with the references, so the status reads one state: the code it names
    // is not loaded, and the registry says why the catch-up failed.
    assert_eq!(active(&registry).await, CodeRef::from(named(other.id)));
    assert!(!runs_loaded(&registry));
    assert!(registry.status().await.unwrap().catch_up_failure.is_some());
    // Whatever else publishes meanwhile publishes the code as it is: still not loaded.
    promote(&registry, other.id).await;
    assert!(!runs_loaded(&registry));
    std::fs::remove_dir(&artifact).unwrap();
    store.put_artifact(b"other").await.unwrap();
    // The next intentional operation finds a reference without loaded code, and finishes.
    registry.baseline().await.unwrap();
    assert_eq!(active(&registry).await, CodeRef::from(named(other.id)));
    assert!(runs_loaded(&registry));
    assert!(registry.status().await.unwrap().catch_up_failure.is_none());
}

#[tokio::test]
async fn a_late_failure_after_replacement_does_not_roll_back_or_publish_a_notice() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(open_store(dir.path()).await);
    let runtime = Arc::new(ScriptedRuntime::default());
    for bytes in [FACTORY_BYTES, b"old", b"new"] {
        runtime.insert(bytes, loaded(ScriptedProvider::new(vec![])));
    }
    let registry = open(&store, runtime).await;
    let old = register_source(&registry, "fixture", b"old").await;
    let new = register_source(&registry, "fixture", b"new").await;
    let session = root_named(&store, "notice").await;
    registry
        .report(
            &named(old.id).into(),
            Verdict::Failed(fault(code::PLUGIN_TRAP)),
            Some(session.id),
        )
        .await
        .unwrap();
    let history = store.registry().await.unwrap();
    assert_eq!(
        history.node.plugins[&old.id.plugin]
            .active
            .as_ref()
            .unwrap()
            .code(),
        CodeRef::from(named(new.id)).code
    );
    assert_eq!(history.node.health[&named(old.id)], Health::Trial);
    assert!(store.pending(session.id).await.unwrap().is_empty());
}

#[tokio::test]
async fn registration_discards_preparation_when_its_plugin_or_configuration_changes() {
    for change_config in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(open_store(dir.path()).await);
        let scripted = Arc::new(ScriptedRuntime::default());
        for bytes in [FACTORY_BYTES, b"late", b"winner"] {
            scripted.insert(bytes, loaded(ScriptedProvider::new(vec![])));
        }
        let runtime = Arc::new(PausedLoad {
            runtime: scripted,
            pause: Mutex::new(Some(ContentHash::of(b"late"))),
            unavailable: Mutex::new(None),
            entered: Notify::new(),
            resume: Notify::new(),
        });
        let registry = open(&store, runtime.clone()).await;
        let registering = submit(&registry, source_request("fixture", b"late"));
        let change = async {
            runtime.entered.notified().await;
            if change_config {
                let mut document = configuration();
                document["run"] = serde_json::json!({"max_rounds": 7});
                submit(&registry, configuration_request(document))
                    .await
                    .unwrap();
            } else {
                register_source(&registry, "fixture", b"winner").await;
            }
            runtime.resume.notify_one();
        };
        let (result, ()) = tokio::join!(registering, change);
        assert!(matches!(result, Err(RegistryError::Conflict(_))));
        assert!(
            store
                .registry()
                .await
                .unwrap()
                .intent
                .generations
                .values()
                .all(|record| record.artifact().unwrap() != ContentHash::of(b"late"))
        );
        let first: &[u8] = if change_config {
            FACTORY_BYTES
        } else {
            b"winner"
        };
        assert_eq!(
            active_activation(&registry).await.artifact,
            ContentHash::of(first)
        );
    }
}

#[tokio::test]
async fn rollback_cannot_overwrite_a_registration_committed_during_loading() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(open_store(dir.path()).await);
    let scripted = Arc::new(ScriptedRuntime::default());
    for bytes in [FACTORY_BYTES, b"one", b"two", b"three"] {
        scripted.insert(bytes, loaded(ScriptedProvider::new(vec![])));
    }
    let runtime = Arc::new(PausedLoad {
        runtime: scripted,
        pause: Mutex::new(None),
        unavailable: Mutex::new(None),
        entered: Notify::new(),
        resume: Notify::new(),
    });
    let registry = open(&store, runtime.clone()).await;
    let one = register_source(&registry, "fixture", b"one").await;
    promote(&registry, one.id).await;
    let two = register_source(&registry, "fixture", b"two").await;
    promote(&registry, two.id).await;
    drop(registry);
    let registry = reopen_without_adapter(&store, &runtime, one.artifact().unwrap()).await;
    *runtime.pause.lock().unwrap() = Some(one.artifact().unwrap());
    let rollback = tokio::spawn({
        let registry = registry.clone();
        async move { registry.rollback().await }
    });
    runtime.entered.notified().await;
    let three = register_source(&registry, "fixture", b"three").await;
    runtime.resume.notify_one();
    assert!(matches!(
        rollback.await.unwrap(),
        Err(RegistryError::Conflict(_))
    ));
    assert_eq!(store.registry().await.unwrap().intent.generations.len(), 3);
    assert_eq!(active(&registry).await, CodeRef::from(named(three.id)));
    registry.rollback().await.unwrap();
    assert_eq!(active(&registry).await, CodeRef::from(named(two.id)));
}

#[tokio::test]
async fn automatic_rollback_discards_preparation_after_registration_or_promotion() {
    for promote_current in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(open_store(dir.path()).await);
        let scripted = Arc::new(ScriptedRuntime::default());
        for bytes in [FACTORY_BYTES, b"healthy", b"trial"] {
            scripted.insert(bytes, loaded(ScriptedProvider::new(vec![])));
        }
        let runtime = Arc::new(PausedLoad {
            runtime: scripted,
            pause: Mutex::new(None),
            unavailable: Mutex::new(None),
            entered: Notify::new(),
            resume: Notify::new(),
        });
        let registry = open(&store, runtime.clone()).await;
        let healthy = register_source(&registry, "fixture", b"healthy").await;
        promote(&registry, healthy.id).await;
        let trial = register_source(&registry, "fixture", b"trial").await;
        drop(registry);
        let registry = reopen_without_adapter(&store, &runtime, healthy.artifact().unwrap()).await;
        *runtime.pause.lock().unwrap() = Some(healthy.artifact().unwrap());
        let session = root_named(&store, "notice").await;
        let report = tokio::spawn({
            let registry = registry.clone();
            async move {
                registry
                    .report(
                        &named(trial.id).into(),
                        Verdict::Failed(fault(code::PLUGIN_TRAP)),
                        Some(session.id),
                    )
                    .await
            }
        });
        runtime.entered.notified().await;
        let expected = if promote_current {
            promote(&registry, trial.id).await;
            trial.id
        } else {
            register_source(&registry, "fixture", b"trial").await.id
        };
        runtime.resume.notify_one();
        report.await.unwrap().unwrap();
        assert_eq!(
            registry
                .view()
                .exports
                .completion(&fixture_endpoint("fixture"), false)
                .unwrap()
                .code,
            CodeRef::from(named(expected))
        );
        assert!(
            store
                .registry()
                .await
                .unwrap()
                .node
                .health
                .values()
                .all(|health| health.failure().is_none())
        );
        assert!(store.pending(session.id).await.unwrap().is_empty());
    }
}

/// Retained bytes may outlive an adapter that could not be loaded at startup.
async fn reopen_without_adapter(
    store: &Arc<SqliteStore>,
    runtime: &Arc<PausedLoad>,
    artifact: ContentHash,
) -> Arc<Registry> {
    *runtime.unavailable.lock().unwrap() = Some(artifact);
    let registry = open(store, runtime.clone()).await;
    *runtime.unavailable.lock().unwrap() = None;
    registry
}

/// The same source directory, built into other bytes; none for code not built from one.
fn with_artifact(origin: &Origin, artifact: ContentHash) -> Option<Origin> {
    match origin {
        Origin::Directory { source, .. } => Some(Origin::Directory {
            source: *source,
            artifact,
        }),
        Origin::Factory | Origin::Settings { .. } | Origin::FactorySettings => None,
    }
}
