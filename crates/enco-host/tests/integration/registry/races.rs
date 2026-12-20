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
    let one = register_source(&store, &registry, "fixture", b"one").await;
    promote(&registry, one.id).await;
    let two = register_source(&store, &registry, "fixture", b"two").await;
    promote(&registry, two.id).await;
    *runtime.pause.lock().unwrap() = Some(ContentHash::of(b"three"));
    let registering = submit(&registry, source_request(&store, "fixture", b"three").await);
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
    let one = register_source(&store, &registry, "fixture", b"one").await;
    *runtime.pause.lock().unwrap() = Some(ContentHash::of(b"late"));
    let registering = submit(&registry, source_request(&store, "fixture", b"late").await);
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
    // A request prepared on the registration before the winner has a stale base, which planning
    // refuses whether or not the node has followed the winner.
    let stale = RegistrationRequest {
        instructions: Default::default(),
        base: Some(one.id.registration),
        ..source_request(&store, "fixture", b"late").await
    };
    assert!(matches!(
        registry.register(stale).await,
        Err(RegistryError::Conflict(_))
    ));
    // The node's next try takes it to the winner.
    catch_up(&registry).await.unwrap();
    assert_eq!(active(&registry).await, CodeRef::from(named(winner.id)));
    let late = register_source(&store, &registry, "fixture", b"late").await;
    assert_eq!(late.id.registration.0, winner.id.registration.0 + 1);
}

#[tokio::test]
async fn a_node_that_cannot_obtain_its_target_stays_and_follows_once_it_can() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(open_store(dir.path()).await);
    let scripted = Arc::new(ScriptedRuntime::default());
    for bytes in [FACTORY_BYTES, b"one", b"other"] {
        scripted.insert(bytes, loaded(ScriptedProvider::new(vec![])));
    }
    let registry = open(&store, scripted).await;
    let one = register_source(&store, &registry, "fixture", b"one").await;
    // Another node registers code for the plugin; this node does not hold its artifact.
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
    // The registered layer is the latest registration, and nothing of it is written here: the
    // node stays on the registration it followed through and runs what it ran.
    assert!(catch_up(&registry).await.is_err());
    let registered = registry.registered_intent(None).await.unwrap();
    assert_eq!(registered.registration(), Some(other.id.registration));
    assert_eq!(store.unfollowed().await.unwrap().len(), 1);
    assert_eq!(active(&registry).await, CodeRef::from(named(one.id)));
    let status = registry.status().await.unwrap();
    assert_eq!(status.followed, one.id.registration);
    let behind = status.behind.unwrap();
    assert_eq!(behind.latest, other.id.registration);
    assert!(matches!(
        behind.reason,
        RegistryError::Unobtained(enco_kernel::Unobtained {
            kind: enco_kernel::ContentKind::Artifact,
            hash,
            ..
        }) if Some(hash) == other.artifact()
    ));
    assert!(
        registry
            .view()
            .exports
            .active()
            .all(|active| active.loaded.is_ok())
    );
    store.put_artifact(b"other").await.unwrap();
    // Another try, with the artifact there, takes the node through.
    catch_up(&registry).await.unwrap();
    assert!(store.unfollowed().await.unwrap().is_empty());
    assert_eq!(active(&registry).await, CodeRef::from(named(other.id)));
    let status = registry.status().await.unwrap();
    assert_eq!(status.followed, other.id.registration);
    assert!(status.behind.is_none());
}

/// A follow that passes two registrations is one write: the node runs what the last of them
/// leaves registered, and the owner's rollback returns it to what it ran before both.
#[tokio::test]
async fn a_follow_past_two_registrations_is_rolled_back_as_one() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(open_store(dir.path()).await);
    let scripted = Arc::new(ScriptedRuntime::default());
    for bytes in [FACTORY_BYTES, b"one", b"other"] {
        scripted.insert(bytes, loaded(ScriptedProvider::new(vec![])));
    }
    let registry = open(&store, scripted).await;
    let one = register_source(&store, &registry, "fixture", b"one").await;
    promote(&registry, one.id).await;
    let ran = registry.view().config.registration;
    // Another node registers a configuration and then code for the plugin, and this node
    // follows neither before both are accepted.
    let node = store.member().node;
    let owner = Initiator::Owner { reason: None };
    let mut document = configuration();
    document["run"] = serde_json::json!({"max_rounds": 7});
    let brought = next_registration(&store).await;
    let configured =
        configuration_registration(&store, node, brought, owner.clone(), document).await;
    store.register(CommandId::new(), &configured).await.unwrap();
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
        node,
        initiator: owner,
        names: Default::default(),
        code: [(other.id.plugin, RegisteredCode::Generation)].into(),
        created_at: chrono::Utc::now(),
    };
    let coded = Registration::new(record, vec![other.clone()], None, Default::default()).unwrap();
    store.register(CommandId::new(), &coded).await.unwrap();

    catch_up(&registry).await.unwrap();
    assert_eq!(
        registry.status().await.unwrap().followed,
        other.id.registration
    );
    assert_eq!(active(&registry).await, CodeRef::from(named(other.id)));
    assert_eq!(registry.view().config.registration, brought);

    let rollback = registry.rollback().await.unwrap();
    assert_eq!(rollback.since, one.id.registration);
    assert_eq!(rollback.registration, other.id.registration);
    assert_eq!(active(&registry).await, CodeRef::from(named(one.id)));
    assert_eq!(registry.view().config.registration, ran);
}

/// A registration a follow passes on the way gives no rollback target: the node never ran
/// what it registered, so what it ran before the follow stays the target.
#[tokio::test]
async fn a_registration_passed_on_the_way_is_no_rollback_target() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(open_store(dir.path()).await);
    let scripted = Arc::new(ScriptedRuntime::default());
    for bytes in [FACTORY_BYTES, b"one", b"other"] {
        scripted.insert(bytes, loaded(ScriptedProvider::new(vec![])));
    }
    let registry = open(&store, scripted).await;
    let one = register_source(&store, &registry, "fixture", b"one").await;
    promote(&registry, one.id).await;
    // Another node registers that the plugin follows the host, then code for it again, and
    // this node follows neither before both are accepted.
    let plugin = one.id.plugin;
    let record = |id, code| RegistrationRecord {
        id,
        node: store.member().node,
        initiator: Initiator::Owner { reason: None },
        names: Default::default(),
        code: [(plugin, code)].into(),
        created_at: chrono::Utc::now(),
    };
    let follows = record(next_registration(&store).await, RegisteredCode::Factory);
    let follows = Registration::new(follows, Vec::new(), None, Default::default()).unwrap();
    store.register(CommandId::new(), &follows).await.unwrap();
    let other = GenerationRecord {
        id: GenerationId {
            registration: next_registration(&store).await,
            plugin,
        },
        settings: PluginSettings::default(),
        origin: with_artifact(&one.origin, store.put_artifact(b"other").await.unwrap()).unwrap(),
    };
    let coded = record(other.id.registration, RegisteredCode::Generation);
    let coded = Registration::new(coded, vec![other.clone()], None, Default::default()).unwrap();
    store.register(CommandId::new(), &coded).await.unwrap();

    catch_up(&registry).await.unwrap();
    assert_eq!(active(&registry).await, CodeRef::from(named(other.id)));
    let status = registry.status().await.unwrap();
    let fixture = status.plugins.iter().find(|status| status.id == plugin);
    assert_eq!(
        fixture.unwrap().rollback_target,
        Some(PluginActivation::Generation {
            registration: one.id.registration,
            factory: None,
        })
    );
}

/// A follow replaces a name only where the name is in the end another than it was. A plugin
/// created and removed on the way, and one renamed and renamed back, keep nothing of the rows
/// the follow passed, so the owner's rollback undoes the follow before it.
#[tokio::test]
async fn a_follow_that_leaves_names_as_they_were_replaces_none_of_them() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(open_store(dir.path()).await);
    let scripted = Arc::new(ScriptedRuntime::default());
    for bytes in [FACTORY_BYTES, b"one"] {
        scripted.insert(bytes, loaded(ScriptedProvider::new(vec![])));
    }
    let registry = open(&store, scripted).await;
    let one = register_source(&store, &registry, "fixture", b"one").await;
    let fixture = one.id.plugin;
    let named_by = store.registry().await.unwrap().node.plugins[&fixture].named_by;
    // Another node registers a plugin and renames the fixture, then removes the one and renames
    // the other back, and this node follows neither before both are accepted.
    let passing = PluginId::new();
    let name = |name: Option<&str>| RegisteredName {
        name: name.map(|name| name.parse().unwrap()),
    };
    let record = |id, names: [Option<&str>; 2], code| RegistrationRecord {
        id,
        node: store.member().node,
        initiator: Initiator::Owner { reason: None },
        names: [(passing, name(names[0])), (fixture, name(names[1]))].into(),
        code,
        created_at: chrono::Utc::now(),
    };
    let created = GenerationRecord {
        id: GenerationId {
            registration: next_registration(&store).await,
            plugin: passing,
        },
        settings: PluginSettings::default(),
        origin: with_artifact(&one.origin, store.put_artifact(b"passing").await.unwrap()).unwrap(),
    };
    let there = record(
        created.id.registration,
        [Some("passing"), Some("renamed")],
        [(passing, RegisteredCode::Generation)].into(),
    );
    let there = Registration::new(there, vec![created], None, Default::default()).unwrap();
    store.register(CommandId::new(), &there).await.unwrap();
    let back = record(
        next_registration(&store).await,
        [None, Some("fixture")],
        Default::default(),
    );
    let back = Registration::new(back, Vec::new(), None, Default::default()).unwrap();
    store.register(CommandId::new(), &back).await.unwrap();

    catch_up(&registry).await.unwrap();
    assert_eq!(registry.status().await.unwrap().followed, back.id());
    let node = store.registry().await.unwrap().node;
    assert!(!node.plugins.contains_key(&passing));
    assert_eq!(node.plugins[&fixture].named_by, named_by);
    assert!(node.replaced[&back.id()].names.is_empty());

    let rollback = registry.rollback().await.unwrap();
    assert_eq!(rollback.registration, one.id.registration);
}

/// A removal registered for a plugin this node rolled back to before it had a name changes
/// nothing the node runs, so no follow of it is left to roll back.
#[tokio::test]
async fn the_removal_of_a_plugin_rolled_back_before_its_name_is_no_follow_to_roll_back() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(open_store(dir.path()).await);
    let scripted = Arc::new(ScriptedRuntime::default());
    for bytes in [FACTORY_BYTES, b"custom"] {
        scripted.insert(bytes, loaded(ScriptedProvider::new(vec![])));
    }
    let registry = open(&store, scripted).await;
    let custom = register_source(&store, &registry, "custom", b"custom").await;
    let added = registry.rollback().await.unwrap();
    assert_eq!(added.registration, custom.id.registration);

    let removal = RegistrationRequest {
        instructions: Default::default(),
        initiator: Initiator::Owner { reason: None },
        plugins: [("custom".parse().unwrap(), PluginChange::Remove)].into(),
        configuration: None,
        base: None,
    };
    let removed = submit(&registry, removal).await.unwrap();
    assert!(removed.unfollowed.is_none());
    let node = store.registry().await.unwrap().node;
    assert_eq!(node.plugins[&custom.id.plugin].named_by, None);
    assert!(node.replaced[&removed.registration.id].names.is_empty());
    assert!(matches!(
        registry.rollback().await,
        Err(RegistryError::NoRollbackTarget)
    ));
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
    let old = register_source(&store, &registry, "fixture", b"old").await;
    let new = register_source(&store, &registry, "fixture", b"new").await;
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
        let registering = submit(&registry, source_request(&store, "fixture", b"late").await);
        let change = async {
            runtime.entered.notified().await;
            if change_config {
                let mut document = configuration();
                document["run"] = serde_json::json!({"max_rounds": 7});
                submit(&registry, configuration_request(&store, document).await)
                    .await
                    .unwrap();
            } else {
                register_source(&store, &registry, "fixture", b"winner").await;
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
    let one = register_source(&store, &registry, "fixture", b"one").await;
    promote(&registry, one.id).await;
    let two = register_source(&store, &registry, "fixture", b"two").await;
    promote(&registry, two.id).await;
    drop(registry);
    let registry = reopen_without_adapter(&store, &runtime, one.artifact().unwrap()).await;
    *runtime.pause.lock().unwrap() = Some(one.artifact().unwrap());
    let rollback = tokio::spawn({
        let registry = registry.clone();
        async move { registry.rollback().await }
    });
    runtime.entered.notified().await;
    let three = register_source(&store, &registry, "fixture", b"three").await;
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
        let healthy = register_source(&store, &registry, "fixture", b"healthy").await;
        promote(&registry, healthy.id).await;
        let trial = register_source(&store, &registry, "fixture", b"trial").await;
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
            register_source(&store, &registry, "fixture", b"trial")
                .await
                .id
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
        Origin::Directory { source, sdk, .. } => Some(Origin::Directory {
            source: *source,
            sdk: *sdk,
            artifact,
        }),
        Origin::Factory | Origin::Settings { .. } | Origin::FactorySettings => None,
    }
}
