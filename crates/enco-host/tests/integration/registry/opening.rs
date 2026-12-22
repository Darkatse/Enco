//! What opening the registry establishes from the factory and restores from durable records.
use super::{active, active_activation, loaded, open, promote, register_source};
use crate::support::*;
use enco_core::*;
use enco_host::*;
use enco_kernel::*;
use std::{path::PathBuf, sync::Arc};

#[tokio::test]
async fn opening_aligns_with_this_hosts_factory_code_and_preserves_source_overrides() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(open_store(dir.path()).await);
    let runtime = Arc::new(ScriptedRuntime::default());
    for bytes in [
        b"factory-1".as_slice(),
        b"factory-2",
        b"factory-3",
        b"owner",
    ] {
        runtime.insert(bytes, loaded(ScriptedProvider::new(vec![])));
    }
    let registry = open_registry(
        registry_deps(store.clone(), runtime.clone(), b"factory-1"),
        configuration_request(&store, configuration()).await,
    )
    .await
    .unwrap();
    let first = active(&registry).await;
    drop(registry);
    let registry = open_registry(
        registry_deps(store.clone(), runtime.clone(), b"factory-1"),
        configuration_request(&store, configuration()).await,
    )
    .await
    .unwrap();
    assert_eq!(active(&registry).await, first);
    drop(registry);
    let registry = open_registry(
        registry_deps(store.clone(), runtime.clone(), b"factory-2"),
        configuration_request(&store, configuration()).await,
    )
    .await
    .unwrap();
    let second = active(&registry).await;
    // Another host's factory code runs without a registration: none is added, and factory code
    // with empty settings brings no generation.
    let registry_state = store.registry().await.unwrap();
    assert_eq!(registry_state.intent.registrations.len(), 1);
    assert!(registry_state.intent.generations.is_empty());
    assert_eq!(
        second.code,
        PluginCode::Factory {
            artifact: ContentHash::of(b"factory-2")
        }
    );
    assert_ne!(second, first);
    let owner_code = submit(&registry, source_request(&store, "fixture", b"owner").await)
        .await
        .unwrap()
        .generations
        .remove(0);
    drop(registry);
    let registry = open_registry(
        registry_deps(store.clone(), runtime.clone(), b"factory-3"),
        configuration_request(&store, configuration()).await,
    )
    .await
    .unwrap();
    assert_eq!(active(&registry).await, CodeRef::from(named(owner_code.id)));
    assert_eq!(store.registry().await.unwrap().intent.generations.len(), 1);
    drop(registry);
    // A contract upgrade can make every older artifact unloadable, including the active one.
    let runtime = Arc::new(ScriptedRuntime::default());
    runtime.insert(b"factory-4", loaded(ScriptedProvider::new(vec![])));
    let registry = open_registry(
        registry_deps(store.clone(), runtime.clone(), b"factory-4"),
        configuration_request(&store, configuration()).await,
    )
    .await
    .unwrap();
    assert_eq!(
        active(&registry).await.code,
        PluginCode::Factory {
            artifact: ContentHash::of(b"factory-4")
        }
    );
    drop(registry);
    let mut deps = registry_deps(store.clone(), runtime, b"factory-4");
    deps.factory[0].id = PluginId::new();
    assert!(matches!(
        open_registry(deps, configuration_request(&store, configuration()).await).await,
        Err(RegistryError::FactoryIdentity(_))
    ));
}

#[tokio::test]
async fn overlapping_table_owners_are_rejected_before_any_generation_is_written() {
    for table in ["owner", "absent"] {
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(open_store(dir.path()).await);
        let owners = if table == "owner" {
            vec![TableOwner {
                tables: &[enco_kernel::ConfigTable::Single("owner")],
                declare: |_, _| Ok(enco_kernel::TableDeclaration::default()),
            }]
        } else {
            vec![
                TableOwner {
                    tables: &[enco_kernel::ConfigTable::Single("absent")],
                    declare: |_, _| Ok(enco_kernel::TableDeclaration::default()),
                },
                TableOwner {
                    tables: &[enco_kernel::ConfigTable::Single("absent")],
                    declare: |_, _| Ok(enco_kernel::TableDeclaration::default()),
                },
            ]
        };
        let result = open_registry(
            RegistryDeps {
                owners,
                ..registry_deps(
                    store.clone(),
                    Arc::new(ScriptedRuntime::default()),
                    FACTORY_BYTES,
                )
            },
            configuration_request(&store, configuration()).await,
        )
        .await;
        assert!(matches!(result, Err(RegistryError::TableOwner(name)) if name == table));
        let records = store.registry().await.unwrap();
        assert!(records.intent.generations.is_empty() && records.intent.configurations.is_empty());
    }
}

/// A node that runs an earlier configuration starts on a host that cannot interpret the
/// registered one, and its status is still given: that is where the owner sees how it stands.
#[tokio::test]
async fn status_is_given_when_this_host_cannot_interpret_the_registered_configuration() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(open_store(dir.path()).await);
    let deps = || {
        let runtime = factory_runtime(loaded(ScriptedProvider::new(vec![])));
        registry_deps(store.clone(), runtime, FACTORY_BYTES)
    };
    let first = configuration_request(&store, configuration()).await;
    let registry = open_registry(deps(), first).await.unwrap();
    let running = registry.view().config.registration;
    let mut document = configuration();
    document["profile"]["default"]["tools"] = serde_json::json!(LIFELINE);
    let request = configuration_request(&store, document).await;
    let registered = submit(&registry, request).await.unwrap().registration.id;
    registry.rollback().await.unwrap();
    drop(registry);

    // The host that takes over requires one tool more of the profiles that ask for its lifeline.
    let mut deps = deps();
    deps.lifeline.push("another".into());
    let again = configuration_request(&store, configuration()).await;
    let registry = open_registry(deps, again).await.unwrap();
    let config = registry.status().await.unwrap().config;
    assert_eq!((config.running, config.registered), (running, registered));
    assert_eq!(config.unknown_nodes, []);
}

/// Durable active state left by a process; `older` is the healthy generation before it.
struct Crashed {
    dir: tempfile::TempDir,
    store: Arc<SqliteStore>,
    runtime: Arc<ScriptedRuntime>,
    factory: CodeRef,
    latest: GenerationId,
    older_artifact: ContentHash,
    latest_artifact: ContentHash,
}

impl Crashed {
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(open_store(dir.path()).await);
        let runtime = Arc::new(ScriptedRuntime::default());
        for bytes in [FACTORY_BYTES, b"older", b"latest"] {
            runtime.insert(bytes, loaded(ScriptedProvider::new(vec![])));
        }
        let registry = open(&store, runtime.clone()).await;
        let factory = active(&registry).await;
        let older = register_source(&store, &registry, "fixture", b"older").await;
        promote(&registry, older.id).await;
        let latest = register_source(&store, &registry, "fixture", b"latest").await;
        promote(&registry, latest.id).await;
        drop(registry);
        Self {
            dir,
            store,
            runtime,
            factory,
            latest: latest.id,
            older_artifact: older.artifact().unwrap(),
            latest_artifact: latest.artifact().unwrap(),
        }
    }

    fn artifact(&self, hash: &ContentHash) -> PathBuf {
        self.dir
            .path()
            .join("artifacts")
            .join(format!("{hash}.wasm"))
    }

    async fn open(&self) -> Arc<Registry> {
        open(&self.store, self.runtime.clone()).await
    }

    /// Loses the committed artifact and corrupts the one before it, then reopens.
    async fn lose_artifacts(&self) -> Arc<Registry> {
        std::fs::remove_file(self.artifact(&self.latest_artifact)).unwrap();
        std::fs::write(self.artifact(&self.older_artifact), b"corrupt").unwrap();
        self.open().await
    }
}

#[tokio::test]
async fn recovery_uses_the_committed_activation() {
    let crashed = Crashed::new().await;
    let registry = crashed.open().await;
    assert_eq!(
        registry
            .view()
            .exports
            .completion(&fixture_endpoint("fixture"), false)
            .unwrap()
            .code,
        CodeRef::from(named(crashed.latest))
    );
}

#[tokio::test]
async fn recovery_skips_missing_and_corrupt_artifacts() {
    let crashed = Crashed::new().await;
    let registry = crashed.lose_artifacts().await;
    assert_eq!(active(&registry).await, crashed.factory);
    let history = crashed.store.registry().await.unwrap();
    for record in history
        .intent
        .generations
        .values()
        .filter(|record| record.id.plugin == FIXTURE_ID.parse().unwrap())
    {
        assert_eq!(history.node.health[&named(record.id)], Health::Healthy);
    }
}

#[tokio::test]
async fn rollback_and_recovery_skip_lost_artifacts_of_a_registered_plugin() {
    let crashed = Crashed::new().await;
    let registry = crashed.lose_artifacts().await;
    let intended = registry.registered_intent(None).await.unwrap().plugins["fixture"]
        .selected
        .as_ref()
        .unwrap()
        .here;
    let only = register_source(&crashed.store, &registry, "custom", b"latest").await;
    promote(&registry, only.id).await;
    let newer = register_source(&crashed.store, &registry, "custom", b"older").await;
    assert_eq!(
        crashed
            .store
            .artifact(&newer.artifact().unwrap())
            .await
            .unwrap(),
        b"older"
    );
    std::fs::remove_file(crashed.artifact(&only.artifact().unwrap())).unwrap();
    registry.rollback().await.unwrap();
    assert!(
        registry
            .view()
            .exports
            .completion(&fixture_endpoint("custom"), false)
            .is_err()
    );
    drop(registry);
    // Both custom artifacts are now unavailable; recovery leaves it registered without exports.
    let registry = crashed.open().await;
    assert_eq!(
        registry
            .view()
            .exports
            .completion(&fixture_endpoint("custom"), false)
            .err()
            .unwrap()
            .code,
        code::PLUGIN_UNAVAILABLE
    );
    let restored = registry.registered_intent(None).await.unwrap();
    assert_eq!(
        restored.plugins["fixture"].selected.as_ref().unwrap().here,
        intended
    );
    let history = crashed.store.registry().await.unwrap();
    assert_eq!(history.node.health[&named(only.id)], Health::Healthy);
    assert_eq!(history.node.health[&named(newer.id)], Health::Trial);
}

#[tokio::test]
async fn registering_new_factory_code_preserves_rollback_content() {
    let root = tempfile::tempdir().unwrap();
    let runtime = Arc::new(ScriptedRuntime::default());
    let provider = ScriptedProvider::new(vec![]);
    runtime.insert(FACTORY_BYTES, loaded(provider.clone()));
    runtime.insert(b"new-factory", loaded(provider));
    let store = Arc::new(open_store(root.path()).await);
    let registry = super::open(&store, runtime.clone()).await;
    let mut document = configuration();
    document["plugin"] = serde_json::json!({"fixture": {"config": {"label": "good"}}});
    submit(
        &registry,
        configuration_request(&store, document.clone()).await,
    )
    .await
    .unwrap();
    let good = active(&registry).await;
    for _ in 0..TRIAL_CALLS {
        registry.report(&good, Verdict::Ok, None).await.unwrap();
    }
    document["plugin"]["fixture"]["config"]["label"] = "bad".into();
    submit(&registry, configuration_request(&store, document).await)
        .await
        .unwrap();
    registry
        .report(
            &active(&registry).await,
            Verdict::Failed(super::fault(code::PLUGIN_TRAP)),
            None,
        )
        .await
        .unwrap();
    assert_eq!(active(&registry).await, good);
    drop(registry);
    let registry = open_registry(
        registry_deps(store.clone(), runtime, b"new-factory"),
        configuration_request(&store, configuration()).await,
    )
    .await
    .unwrap();
    submit(
        &registry,
        RegistrationRequest {
            instructions: Default::default(),
            initiator: Initiator::Owner { reason: None },
            plugins: [("fixture".parse().unwrap(), PluginChange::Factory)].into(),
            base: None,
            configuration: None,
        },
    )
    .await
    .unwrap();
    let upgraded = active_activation(&registry).await;
    assert_eq!(upgraded.artifact, ContentHash::of(b"new-factory"));
    assert_eq!(upgraded.settings.config, serde_json::json!({"label":"bad"}));
    let factory = registry
        .view()
        .exports
        .completion(&fixture_endpoint("fixture"), true)
        .unwrap()
        .code;
    assert_ne!(upgraded.reference.code(), factory.code);
    assert_eq!(
        registry.status().await.unwrap().plugins[0]
            .rollback_target
            .unwrap()
            .code(),
        good.code
    );
    registry
        .report(
            &active(&registry).await,
            Verdict::Failed(super::fault(code::PLUGIN_TRAP)),
            None,
        )
        .await
        .unwrap();
    // Recovery lands on the healthy settings on the earlier host's bytes, which then move to
    // this host's, with the earlier bytes kept as the rollback target.
    let realigned = CodeRef {
        plugin: good.plugin,
        code: PluginCode::Generation {
            registration: good.generation().unwrap().id.registration,
            factory: Some(ContentHash::of(b"new-factory")),
        },
    };
    assert_eq!(active(&registry).await, realigned);
    assert_eq!(
        registry.status().await.unwrap().plugins[0]
            .rollback_target
            .unwrap()
            .code(),
        good.code
    );
}

#[tokio::test]
async fn rejected_settings_do_not_register_either_plugin_or_configuration() {
    let root = tempfile::tempdir().unwrap();
    let runtime = Arc::new(ScriptedRuntime::default());
    runtime.insert(FACTORY_BYTES, loaded(ScriptedProvider::new(vec![])));
    let store = Arc::new(open_store(root.path()).await);
    let registry = super::open(&store, runtime).await;
    let before = store.registry().await.unwrap();
    let mut document = configuration();
    document["plugin"] = serde_json::json!({"fixture": {"config": {"label": "good"}}});
    let sql = rusqlite::Connection::open(root.path().join("enco.db")).unwrap();
    sql.execute_batch("CREATE TRIGGER reject_settings BEFORE INSERT ON plugin_generations BEGIN SELECT RAISE(FAIL, 'reject settings'); END").unwrap();
    assert!(
        submit(
            &registry,
            configuration_request(&store, document.clone()).await
        )
        .await
        .is_err()
    );
    let rejected = store.registry().await.unwrap();
    assert_eq!(rejected.intent.configurations, before.intent.configurations);
    assert_eq!(rejected.intent.generations, before.intent.generations);
    assert_eq!(
        registry.view().config.registration,
        before.node.configuration.unwrap()
    );
    sql.execute_batch("DROP TRIGGER reject_settings").unwrap();
}
