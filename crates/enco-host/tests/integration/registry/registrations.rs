use super::{active, active_activation, promote};
use crate::support::*;
use enco_core::*;
use enco_host::FullNodeStore;
use enco_kernel::*;
use std::{path::Path, sync::Arc};

async fn open(
    root: &Path,
    runtime: Arc<dyn Runtime>,
    bytes: &'static [u8],
    document: serde_json::Value,
) -> (Arc<FullNodeStore>, Arc<Registry>) {
    let store = Arc::new(open_store(root).await);
    let registry = open_registry(
        registry_deps(store.clone(), runtime, bytes),
        configuration_request(&store, document).await,
    )
    .await
    .unwrap();
    (store, registry)
}

fn runtime(artifacts: &[&[u8]]) -> Arc<ScriptedRuntime> {
    let runtime = Arc::new(ScriptedRuntime::default());
    for bytes in artifacts {
        let provider = ScriptedProvider::new(vec![reply(&String::from_utf8_lossy(bytes))]);
        runtime.insert(bytes, fixture(provider.clone(), provider));
    }
    runtime
}

#[tokio::test]
async fn repeated_factory_activation_does_not_make_an_undone_registration_effective_again() {
    let root = tempfile::tempdir().unwrap();
    let (store, registry) = open(
        root.path(),
        runtime(&[FACTORY_BYTES, b"custom"]),
        FACTORY_BYTES,
        configuration(),
    )
    .await;
    let factory = active(&registry).await;
    let mut stale = source_request(&store, "fixture", b"custom").await;
    stale.base = registry
        .registered_intent(None)
        .await
        .unwrap()
        .registration();
    let custom = submit(
        &registry,
        source_request(&store, "fixture", b"custom").await,
    )
    .await
    .unwrap();
    let custom_generation = custom.given()[0].id;
    promote(&registry, custom_generation).await;
    let restored = submit(
        &registry,
        RegistrationRequest {
            instructions: Default::default(),
            initiator: Initiator::Owner { reason: None },
            plugins: [("fixture".parse().unwrap(), PluginRequest::Factory)].into(),
            base: None,
            configuration: None,
        },
    )
    .await
    .unwrap();
    let factory_itself = restored.given().remove(0);
    assert_eq!(factory_itself.code, Some(CodeChoice::Factory));
    assert_eq!(factory_itself.settings, PluginSettings::default());
    assert!(matches!(
        registry.register(stale).await,
        Err(RegistryError::NotNext)
    ));
    assert_eq!(
        registry.rollback().await.unwrap().registration,
        restored.registration.id
    );
    assert_eq!(
        registry.rollback().await.unwrap().registration,
        custom.registration.id
    );
    assert!(matches!(
        registry.rollback().await,
        Err(RegistryError::NoRollbackTarget)
    ));
    assert_eq!(active(&registry).await, factory);
}

#[tokio::test]
async fn rename_round_trip_rolls_back_by_name_version() {
    let root = tempfile::tempdir().unwrap();
    let (store, registry) = open(
        root.path(),
        runtime(&[FACTORY_BYTES, b"custom"]),
        FACTORY_BYTES,
        configuration(),
    )
    .await;
    let created = submit(&registry, source_request(&store, "a", b"custom").await)
        .await
        .unwrap();
    let identity = created.given()[0].id.plugin;
    let rename = |name: &str, to: &str| RegistrationRequest {
        instructions: Default::default(),
        initiator: Initiator::Owner { reason: None },
        plugins: [(
            name.parse().unwrap(),
            PluginRequest::Rename(to.parse().unwrap()),
        )]
        .into(),
        base: None,
        configuration: None,
    };
    // Renaming a plugin to the name it has changes nothing, so there is nothing to register.
    assert!(matches!(
        submit(&registry, rename("a", "a")).await,
        Err(RegistryError::Fault(RegistryFault::EmptyRequest))
    ));
    // A rename registers no settings, so none that changed may come with it.
    let mut document = configuration();
    document["plugin"] = serde_json::json!({"b": {"config": {"label": "new"}}});
    let changed = RegistrationRequest {
        configuration: Some(configuration_source(&store, document).await),
        ..rename("a", "b")
    };
    assert!(matches!(
        submit(&registry, changed).await,
        Err(RegistryError::Fault(RegistryFault::RenameWithSettings(name))) if name.as_str() == "b"
    ));
    for (name, to) in [("a", "b"), ("b", "a")] {
        submit(&registry, rename(name, to)).await.unwrap();
    }
    for expected in [Some("b"), Some("a"), None] {
        registry.rollback().await.unwrap();
        let status = registry.status().await.unwrap();
        let plugin = status
            .plugins
            .iter()
            .find(|plugin| plugin.id == identity)
            .unwrap();
        assert_eq!(plugin.running.name().map(PluginName::as_str), expected);
    }
    assert!(matches!(
        registry.rollback().await,
        Err(RegistryError::NoRollbackTarget)
    ));
}

#[tokio::test]
async fn retained_files_are_bounded_and_a_pinned_adapter_outlives_its_file() {
    let root = tempfile::tempdir().unwrap();
    let versions: Vec<_> = (2..=10)
        .map(|n| format!("version-{n}").into_bytes())
        .collect();
    let artifacts: Vec<&[u8]> = [FACTORY_BYTES, b"one"]
        .into_iter()
        .chain(versions.iter().map(Vec::as_slice))
        .collect();
    let runtime = runtime(&artifacts);
    let (store, registry) =
        open(root.path(), runtime.clone(), FACTORY_BYTES, configuration()).await;
    let first = submit(&registry, source_request(&store, "fixture", b"one").await)
        .await
        .unwrap()
        .given()
        .remove(0);
    promote(&registry, first.id).await;
    let pinned = registry
        .view()
        .exports
        .completion(&fixture_endpoint("fixture"), false)
        .unwrap();
    for (index, bytes) in versions.iter().enumerate() {
        let generation = submit(&registry, source_request(&store, "fixture", bytes).await)
            .await
            .unwrap()
            .given()
            .remove(0);
        if index % 3 == 1 {
            registry
                .report(
                    &named(generation.id).into(),
                    Verdict::Failed(super::fault(code::PLUGIN_TRAP)),
                    None,
                )
                .await
                .unwrap();
        } else {
            promote(&registry, generation.id).await;
        }
        assert!(
            std::fs::read_dir(root.path().join("artifacts"))
                .unwrap()
                .count()
                <= 3
        );
        // The factory plugins, `first` and each version so far.
        assert_eq!(
            store.registry().await.unwrap().registrations.len(),
            index + 3
        );
    }
    assert!(matches!(
        store.artifact(&first.artifact().unwrap()).await,
        Err(StoreError::Artifact(_))
    ));
    let reply = pinned
        .adapter
        .complete(
            &fixture_endpoint("fixture").settings,
            ProviderRequest {
                messages: vec![],
                tools: vec![],
                max_output_tokens: 64.try_into().unwrap(),
            },
            None,
        )
        .await
        .unwrap()
        .result
        .unwrap();
    assert_eq!(reply.message, Message::text(Role::Assistant, "one"));
    let orphan = ContentHash::of(b"orphan");
    std::fs::write(
        root.path().join("artifacts").join(format!("{orphan}.wasm")),
        b"orphan",
    )
    .unwrap();
    drop(registry);
    close(store).await;
    let (store, reopened) = open(root.path(), runtime, FACTORY_BYTES, configuration()).await;
    assert!(matches!(
        store.artifact(&orphan).await,
        Err(StoreError::Artifact(_))
    ));
    assert_eq!(
        active_activation(&reopened).await.artifact,
        ContentHash::of(b"version-10")
    );
}

#[tokio::test]
async fn a_registration_the_control_plane_did_not_decide_keeps_its_artifact_until_it_is_followed() {
    let root = tempfile::tempdir().unwrap();
    let artifacts = runtime(&[FACTORY_BYTES, b"one", b"unknown", b"refused"]);
    let (store, registry) = open(
        root.path(),
        artifacts.clone(),
        FACTORY_BYTES,
        configuration(),
    )
    .await;
    submit(&registry, source_request(&store, "fixture", b"one").await)
        .await
        .unwrap();
    let before = store.registry().await.unwrap();
    let sql = rusqlite::Connection::open(root.path().join("enco.db")).unwrap();
    sql.execute_batch("CREATE TRIGGER reject_registration BEFORE INSERT ON registrations BEGIN SELECT RAISE(FAIL, 'registration unavailable'); END").unwrap();
    // The control plane takes the command and stops applying it: it may yet be accepted.
    assert!(matches!(
        submit(
            &registry,
            source_request(&store, "fixture", b"unknown").await
        )
        .await,
        Err(RegistryError::Control(
            enco_kernel::ControlError::DecisionUnknown { .. }
        ))
    ));
    assert_eq!(
        store.registry().await.unwrap().registrations,
        before.registrations
    );
    // The control plane has stopped: it takes nothing more, and what it refuses brings nothing.
    assert!(matches!(
        submit(
            &registry,
            source_request(&store, "fixture", b"refused").await
        )
        .await,
        Err(RegistryError::Control(
            enco_kernel::ControlError::Unavailable(enco_kernel::Unavailable::Stopped { .. })
        ))
    ));
    assert!(matches!(
        store.artifact(&ContentHash::of(b"refused")).await,
        Err(StoreError::Artifact(_))
    ));
    // What runs here still recovers, and its cleanup keeps the artifact no reference names yet.
    registry.rollback().await.unwrap();
    let unknown = ContentHash::of(b"unknown");
    store.artifact(&unknown).await.unwrap();
    sql.execute_batch("DROP TRIGGER reject_registration")
        .unwrap();
    drop(registry);
    close(store).await;
    // The replica applies the command when it runs again, and the node follows the registration.
    let (store, reopened) = open(root.path(), artifacts, FACTORY_BYTES, configuration()).await;
    assert_eq!(active_activation(&reopened).await.artifact, unknown);
    assert_eq!(
        store.registry().await.unwrap().registrations.len(),
        before.registrations.len() + 1
    );
}

#[tokio::test]
async fn an_accepted_registration_the_node_could_not_follow_stands_and_is_followed_before_a_rollback()
 {
    let root = tempfile::tempdir().unwrap();
    let (store, registry) = open(
        root.path(),
        runtime(&[FACTORY_BYTES, b"one", b"two"]),
        FACTORY_BYTES,
        configuration(),
    )
    .await;
    let one = submit(&registry, source_request(&store, "fixture", b"one").await)
        .await
        .unwrap();
    let sql = rusqlite::Connection::open(root.path().join("enco.db")).unwrap();
    sql.execute_batch("CREATE TRIGGER refuse_follow BEFORE INSERT ON followed BEGIN SELECT RAISE(FAIL, 'follow unavailable'); END").unwrap();
    // The control plane accepts it; this node fails to write that it follows it.
    let two = submit(&registry, source_request(&store, "fixture", b"two").await)
        .await
        .unwrap();
    assert!(two.unfollowed.is_some());
    // The code it chose does not run here yet, so the result does not say it is on trial.
    let [
        UnitChange::Plugin {
            change: PluginChangeKind::Code { here, .. },
            ..
        },
    ] = two.changes.as_slice()
    else {
        panic!("one plugin was given code: {:?}", two.changes);
    };
    assert!(here.health.is_none() && !here.active);
    assert_eq!(store.unfollowed().await.unwrap().len(), 1);
    assert_eq!(
        active(&registry).await,
        CodeRef::from(named(one.given()[0].id))
    );
    sql.execute_batch("DROP TRIGGER refuse_follow").unwrap();
    // The owner undoes the newest change: the node follows it first, so that is the one undone.
    let rollback = registry.rollback().await.unwrap();
    assert_eq!(rollback.registration, two.registration.id);
    assert!(store.unfollowed().await.unwrap().is_empty());
}

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

#[tokio::test]
async fn a_registration_followed_at_startup_leaves_what_following_it_at_once_leaves() {
    let root = tempfile::tempdir().unwrap();
    let artifacts = runtime(&[FACTORY_BYTES, b"one", b"two"]);
    let home = |name: &str| root.path().join(name);
    let (store, registry) = open(
        &home("late"),
        artifacts.clone(),
        FACTORY_BYTES,
        configuration(),
    )
    .await;
    let one = submit(&registry, source_request(&store, "fixture", b"one").await)
        .await
        .unwrap();
    promote(&registry, one.given()[0].id).await;
    drop(registry);
    close(store).await;
    // Two nodes with the same history: one follows the next registration as it registers it.
    copy_tree(&home("late"), &home("at-once"));
    let (store, registry) = open(
        &home("at-once"),
        artifacts.clone(),
        FACTORY_BYTES,
        configuration(),
    )
    .await;
    let two = submit(&registry, source_request(&store, "fixture", b"two").await)
        .await
        .unwrap();
    assert!(two.unfollowed.is_none());
    drop(registry);
    close(store).await;
    // The other fails to follow it, and stops before it tries again.
    let (store, registry) = open(
        &home("late"),
        artifacts.clone(),
        FACTORY_BYTES,
        configuration(),
    )
    .await;
    let sql = rusqlite::Connection::open(home("late").join("enco.db")).unwrap();
    sql.execute_batch("CREATE TRIGGER refuse_follow BEFORE INSERT ON followed BEGIN SELECT RAISE(FAIL, 'follow unavailable'); END").unwrap();
    let late = submit(&registry, source_request(&store, "fixture", b"two").await)
        .await
        .unwrap();
    assert!(late.unfollowed.is_some());
    assert_eq!(late.registration.id, two.registration.id);
    sql.execute_batch("DROP TRIGGER refuse_follow").unwrap();
    drop((registry, sql));
    close(store).await;
    // After a restart both have the same references, and run the same code.
    let mut nodes = Vec::new();
    for name in ["late", "at-once"] {
        let (store, registry) = open(
            &home(name),
            artifacts.clone(),
            FACTORY_BYTES,
            configuration(),
        )
        .await;
        assert!(store.unfollowed().await.unwrap().is_empty());
        let node = store.registry().await.unwrap().node;
        nodes.push((
            node.plugins,
            node.health,
            node.configuration,
            node.replaced,
            active_activation(&registry).await.artifact,
        ));
    }
    assert!(nodes[0] == nodes[1]);
    assert_eq!(nodes[0].4, ContentHash::of(b"two"));
}

#[tokio::test]
async fn owner_rollback_restores_only_the_still_effective_parts_of_the_latest_batch() {
    let root = tempfile::tempdir().unwrap();
    let (store, registry) = open(
        root.path(),
        runtime(&[FACTORY_BYTES, b"a1", b"b1", b"a2", b"b2", b"other"]),
        FACTORY_BYTES,
        configuration(),
    )
    .await;
    let mut first = source_request(&store, "a", b"a1").await;
    first
        .plugins
        .extend(source_request(&store, "b", b"b1").await.plugins);
    let first = submit(&registry, first).await.unwrap();
    for generation in first.given() {
        promote(&registry, generation.id).await;
    }
    let before = registry.status().await.unwrap();
    let mut document = configuration();
    document["owner"]["timezone"] = "America/New_York".into();
    let batch = async || {
        let mut request = source_request(&store, "a", b"a2").await;
        request
            .plugins
            .extend(source_request(&store, "b", b"b2").await.plugins);
        request.configuration = Some(configuration_source(&store, document.clone()).await);
        request
    };
    let applied = submit(&registry, batch().await).await.unwrap();
    let a = first
        .given()
        .iter()
        .find(|generation| generation.artifact().unwrap() == ContentHash::of(b"a1"))
        .unwrap()
        .id
        .plugin;
    let broken = applied
        .given()
        .iter()
        .find(|generation| generation.id.plugin == a)
        .unwrap()
        .id;
    registry
        .report(
            &named(broken).into(),
            Verdict::Failed(Failure {
                code: code::PLUGIN_TRAP.into(),
                message: "broken a".into(),
                retryable: false,
            }),
            None,
        )
        .await
        .unwrap();
    submit(&registry, source_request(&store, "other", b"other").await)
        .await
        .unwrap();
    let intent = super::intent_tables(root.path());
    registry.rollback().await.unwrap();
    assert_eq!(
        registry.rollback().await.unwrap().registration,
        applied.registration.id
    );
    // The owner's rollback restores this node's references; what was registered stays.
    assert_eq!(super::intent_tables(root.path()), intent);
    submit(&registry, source_request(&store, "extra", b"other").await)
        .await
        .unwrap();
    let after = registry.status().await.unwrap();
    assert_eq!(after.config.running, before.config.running);
    assert_eq!(
        after.registered.configuration().unwrap().content.document,
        document
    );
    for old in first.given() {
        let plugin = after
            .plugins
            .iter()
            .find(|plugin| plugin.id == old.id.plugin)
            .unwrap();
        assert_eq!(running_code(plugin).unwrap(), CodeRef::from(named(old.id)));
        assert_eq!(plugin.differences, vec![Difference::Code]);
    }
}

#[tokio::test]
async fn rejected_recovery_does_not_leave_staged_factory_bytes() {
    let root = tempfile::tempdir().unwrap();
    let (store, registry) = open(
        root.path(),
        runtime(&[FACTORY_BYTES, b"one", b"two"]),
        FACTORY_BYTES,
        configuration(),
    )
    .await;
    let first = submit(&registry, source_request(&store, "fixture", b"one").await)
        .await
        .unwrap()
        .given()
        .remove(0);
    promote(&registry, first.id).await;
    let second = submit(&registry, source_request(&store, "fixture", b"two").await)
        .await
        .unwrap()
        .given()
        .remove(0);
    std::fs::remove_file(
        root.path()
            .join("artifacts")
            .join(format!("{}.wasm", first.artifact().unwrap())),
    )
    .unwrap();
    let sql = rusqlite::Connection::open(root.path().join("enco.db")).unwrap();
    sql.execute_batch("CREATE TRIGGER reject_recovery BEFORE UPDATE ON plugins BEGIN SELECT RAISE(FAIL, 'recovery unavailable'); END").unwrap();
    assert!(registry.rollback().await.is_err());
    assert!(matches!(
        store.artifact(&ContentHash::of(FACTORY_BYTES)).await,
        Err(StoreError::Artifact(_))
    ));
    assert_eq!(active(&registry).await, CodeRef::from(named(second.id)));
}

#[tokio::test]
async fn cleanup_failure_reports_accepted_registration_and_rollback() {
    let root = tempfile::tempdir().unwrap();
    let (store, registry) = open(
        root.path(),
        runtime(&[FACTORY_BYTES, b"one"]),
        FACTORY_BYTES,
        configuration(),
    )
    .await;
    let obstruction = root.path().join("artifacts/unreferenced-directory");
    std::fs::create_dir(&obstruction).unwrap();
    let accepted = submit(&registry, source_request(&store, "fixture", b"one").await)
        .await
        .unwrap();
    assert!(!accepted.warnings.is_empty());
    assert_eq!(
        active(&registry).await,
        CodeRef::from(named(accepted.given()[0].id))
    );
    assert_eq!(
        store.registry().await.unwrap().registrations.last(),
        Some(&accepted.registration)
    );
    let recovered = registry.rollback().await.unwrap();
    assert!(!recovered.warnings.is_empty());
    assert_eq!(
        active_activation(&registry).await.artifact,
        ContentHash::of(FACTORY_BYTES)
    );
    std::fs::remove_dir(obstruction).unwrap();
}

#[tokio::test]
async fn rollback_of_deletion_restores_the_name_and_its_configuration_with_only_healthy_code() {
    for healthy in [false, true] {
        let root = tempfile::tempdir().unwrap();
        let runtime = Arc::new(ScriptedRuntime::default());
        for bytes in [FACTORY_BYTES, b"custom"] {
            let provider = ScriptedProvider::new(vec![reply("probe"), reply("probe")]);
            runtime.insert(bytes, fixture(provider.clone(), provider));
        }
        let (store, registry) = open(root.path(), runtime, FACTORY_BYTES, configuration()).await;
        let mut custom_config = configuration();
        for endpoint in ["reply", "compaction", "embed"] {
            custom_config["endpoint"][endpoint]["plugin"] = "custom".into();
        }
        let mut request = source_request(&store, "custom", b"custom").await;
        request.configuration = Some(configuration_source(&store, custom_config.clone()).await);
        let added = submit(&registry, request).await.unwrap();
        let code = added.given()[0].clone();
        if healthy {
            promote(&registry, code.id).await;
        }
        let deleted = submit(
            &registry,
            RegistrationRequest {
                instructions: Default::default(),
                initiator: Initiator::Owner { reason: None },
                plugins: [("custom".parse().unwrap(), PluginRequest::Remove)].into(),
                configuration: Some(configuration_source(&store, configuration()).await),
                base: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(
            registry.rollback().await.unwrap().registration,
            deleted.registration.id
        );
        let status = registry.status().await.unwrap();
        assert_eq!(registry.view().config.document, custom_config);
        let restored = status
            .plugins
            .iter()
            .find(|plugin| plugin.id == code.id.plugin);
        assert_eq!(restored.is_some(), healthy);
        assert_eq!(
            restored.and_then(running_code),
            healthy.then_some(CodeRef::from(named(code.id)))
        );
        assert_eq!(
            restored
                .and_then(|plugin| plugin.running.name())
                .map(PluginName::as_str),
            healthy.then_some("custom")
        );
    }
}

#[tokio::test]
async fn rollback_restores_the_configuration_active_before_registration() {
    let root = tempfile::tempdir().unwrap();
    let (store, registry) = open(
        root.path(),
        runtime(&[FACTORY_BYTES]),
        FACTORY_BYTES,
        configuration(),
    )
    .await;
    let original = registry.status().await.unwrap().config.running;
    let mut document = configuration();
    document["owner"]["timezone"] = "Europe/Paris".into();
    submit(
        &registry,
        configuration_request(&store, document.clone()).await,
    )
    .await
    .unwrap();
    registry.rollback().await.unwrap();
    document["run"] = serde_json::json!({"max_rounds": 30});
    let latest = submit(&registry, configuration_request(&store, document).await)
        .await
        .unwrap();
    registry.rollback().await.unwrap();
    let status = registry.status().await.unwrap();
    assert_eq!(status.config.running, original);
    let registered = status.registered.configuration().unwrap();
    assert_eq!(registered.registration, latest.registration.id);
    assert_eq!(
        Some(&registered.content),
        latest.registration.configuration.as_ref()
    );
}

#[tokio::test]
async fn empty_requests_and_removal_of_reserved_factory_names_are_rejected() {
    let root = tempfile::tempdir().unwrap();
    let (_, registry) = open(
        root.path(),
        runtime(&[FACTORY_BYTES]),
        FACTORY_BYTES,
        configuration(),
    )
    .await;
    let before = registry
        .registered_intent(None)
        .await
        .unwrap()
        .registration();
    let request = |plugins| RegistrationRequest {
        instructions: Default::default(),
        initiator: Initiator::Owner { reason: None },
        base: None,
        configuration: None,
        plugins,
    };
    assert!(matches!(
        submit(&registry, request(Default::default())).await,
        Err(RegistryError::Fault(RegistryFault::EmptyRequest))
    ));
    assert!(matches!(
        submit(
            &registry,
            request([("fixture".parse().unwrap(), PluginRequest::Remove)].into())
        )
        .await,
        Err(RegistryError::Fault(RegistryFault::FactoryRemoval(name))) if name.as_str() == "fixture"
    ));
    assert_eq!(
        registry
            .registered_intent(None)
            .await
            .unwrap()
            .registration(),
        before
    );
}

#[tokio::test]
async fn new_source_cannot_bind_to_a_name_restored_only_by_rollback() {
    let root = tempfile::tempdir().unwrap();
    let (store, registry) = open(
        root.path(),
        runtime(&[FACTORY_BYTES, b"old", b"new"]),
        FACTORY_BYTES,
        configuration(),
    )
    .await;
    let old = submit(&registry, source_request(&store, "a", b"old").await)
        .await
        .unwrap()
        .given()
        .remove(0);
    submit(
        &registry,
        RegistrationRequest {
            instructions: Default::default(),
            initiator: Initiator::Owner { reason: None },
            base: None,
            configuration: None,
            plugins: [(
                "a".parse().unwrap(),
                PluginRequest::Rename("b".parse().unwrap()),
            )]
            .into(),
        },
    )
    .await
    .unwrap();
    registry.rollback().await.unwrap();
    let before = registry
        .registered_intent(None)
        .await
        .unwrap()
        .registration();
    let result = submit(&registry, source_request(&store, "a", b"new").await).await;
    assert!(
        matches!(&result, Err(RegistryError::Rejected(causes))
            if matches!(causes.as_slice(), [Cause::NameTaken { name }] if name.as_str() == "a")),
        "{:?}",
        result.err()
    );
    let status = registry.status().await.unwrap();
    assert_eq!(status.registered.registration(), before);
    assert_eq!(status.registered.plugins["b"].id, old.id.plugin);
    let plugin = status
        .plugins
        .iter()
        .find(|plugin| plugin.id == old.id.plugin)
        .unwrap();
    assert_eq!(plugin.running.name().map(PluginName::as_str), Some("a"));
    assert_eq!(running_code(plugin).unwrap(), CodeRef::from(named(old.id)));
}
