#![expect(clippy::unwrap_used, reason = "test helpers fail by panicking")]
use crate::support;

use async_trait::async_trait;
use enco_core::*;
use enco_host::{
    SqliteStore,
    development::{Development, DevelopmentError},
    status::{CallStep, FixTarget, Step},
};
use enco_kernel::*;
use std::{path::Path, sync::Arc};
use support::*;
use tokio_util::sync::CancellationToken;

async fn open_following(
    root: &Path,
    runtime: Arc<dyn Runtime>,
    bytes: &'static [u8],
    document: serde_json::Value,
) -> (Arc<SqliteStore>, Arc<Development>, Arc<Registry>) {
    let store = Arc::new(open_store(root).await);
    let (development, registry) = open_home(
        root,
        store.clone(),
        registry_deps(store.clone(), runtime, bytes),
        document,
    )
    .await;
    (store, development, registry)
}

fn runtime(artifacts: &[&[u8]]) -> Arc<ScriptedRuntime> {
    let runtime = Arc::new(ScriptedRuntime::default());
    for bytes in artifacts {
        let provider = ScriptedProvider::new(vec![reply(&String::from_utf8_lossy(bytes))]);
        runtime.insert(bytes, fixture(provider.clone(), provider));
    }
    runtime
}

async fn promote(registry: &Registry, code: &CodeRef) {
    for _ in 0..TRIAL_CALLS {
        registry.report(code, Verdict::Ok, None).await.unwrap();
    }
}

struct ConfiguredFactory;

#[async_trait]
impl Runtime for ConfiguredFactory {
    async fn load(&self, bytes: &[u8], settings: &PluginSettings) -> Result<Loaded, LoadError> {
        if bytes == COMPOSER_BYTES {
            return Ok(composer_loaded(Arc::new(TestComposer)));
        }
        if bytes == b"new"
            && settings
                .config
                .get("label")
                .is_some_and(|label| label != "new")
        {
            return Err(LoadError::Settings("new code requires label=new".into()));
        }
        let provider = ScriptedProvider::new(vec![]);
        Ok(fixture(provider.clone(), provider))
    }
}

#[tokio::test]
async fn emptying_the_settings_of_factory_code_runs_it_as_itself() {
    let root = tempfile::tempdir().unwrap();
    let mut document = configuration();
    document["plugin"] = serde_json::json!({"fixture": {"config": {"label": "old"}}});
    let (_, development, registry) = open_following(
        root.path(),
        Arc::new(ConfiguredFactory),
        b"old",
        document.clone(),
    )
    .await;
    let configured = running_code(&registry.status().await.unwrap().plugins[0]).unwrap();
    assert!(matches!(configured.code, PluginCode::Generation { .. }));
    promote(&registry, &configured).await;
    document.as_object_mut().unwrap().remove("plugin");
    let applied = apply_configuration(root.path(), &development, &registry, &document).await;
    assert!(applied.registered.is_some());
    let status = registry.status().await.unwrap();
    let activation = running_activation(&status.plugins[0]).unwrap();
    // No generation and no trial: the plugin runs the factory code itself again.
    assert!(matches!(
        activation.reference,
        PluginActivation::Factory { .. }
    ));
    assert_eq!(activation.health, None);
    let emptied = registry.history(None, 1).await.unwrap().remove(0);
    assert!(emptied.changes.iter().any(|change| matches!(change,
        UnitChange::Plugin { name, change: PluginChangeKind::Settings { .. } } if name.as_ref() == "fixture")));
    // It chose no code: following the host is still the first registration's choice.
    let intent = registry.registered_intent(None).await.unwrap();
    let chosen = intent.changed_by(&"plugins/fixture".parse().unwrap());
    assert_eq!(chosen.unwrap().registration, RegistrationId(1));
    // The settings it replaced come back with the owner's rollback.
    registry.rollback().await.unwrap();
    assert_eq!(
        running_code(&registry.status().await.unwrap().plugins[0]).unwrap(),
        configured
    );
}

#[tokio::test]
async fn startup_follows_registered_factory_intent_independently_of_working_directories() {
    let root = tempfile::tempdir().unwrap();
    let runtime = runtime(&[b"one", b"two", b"three"]);
    let (store, development, registry) =
        open_following(root.path(), runtime.clone(), b"one", configuration()).await;
    drop(registry);
    // An unregistered, unbuildable override must not prevent a host upgrade from following intent.
    std::fs::create_dir(root.path().join("plugins/fixture")).unwrap();
    std::fs::write(root.path().join("plugins/fixture/Cargo.toml"), "[broken").unwrap();
    let registry = development
        .open(registry_deps(store.clone(), runtime.clone(), b"two"))
        .await
        .unwrap();
    assert_eq!(
        running_activation(&registry.status().await.unwrap().plugins[0])
            .unwrap()
            .artifact,
        ContentHash::of(b"two")
    );
    // Byte-identical source still changes intent and stops host following.
    let custom = source_fixture(
        root.path(),
        &store,
        &development,
        &registry,
        "fixture",
        b"two",
    )
    .await
    .given()
    .remove(0);
    let files = enco_host::development::tree::FileTree::read(&root.path().join("plugins/fixture"))
        .await
        .unwrap();
    let directory = SourceDirectory {
        tree: files.hash(),
        sdk: sdk().hash(),
        artifact: ContentHash::of(b"two"),
    };
    assert_eq!(custom.code, Some(CodeChoice::Directory(directory)));
    assert_eq!(
        registry.registered_intent(None).await.unwrap().plugins["fixture"].source(),
        Some(&CodeSource::Directory {
            registration: custom.id.registration,
            directory,
        })
    );
    drop(registry);
    std::fs::remove_dir_all(root.path().join("plugins/fixture")).unwrap();
    let registry = development
        .open(registry_deps(store.clone(), runtime, b"three"))
        .await
        .unwrap();
    assert_eq!(
        running_code(&registry.status().await.unwrap().plugins[0]).unwrap(),
        CodeRef::from(named(custom.id))
    );
    development
        .apply(
            &registry,
            Initiator::Owner { reason: None },
            &CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(
        running_activation(&registry.status().await.unwrap().plugins[0])
            .unwrap()
            .artifact,
        ContentHash::of(b"three")
    );
    // Removing an identical override changes intent back to factory as well.
    source_fixture(
        root.path(),
        &store,
        &development,
        &registry,
        "fixture",
        b"three",
    )
    .await;
    std::fs::remove_dir_all(root.path().join("plugins/fixture")).unwrap();
    development
        .apply(
            &registry,
            Initiator::Owner { reason: None },
            &CancellationToken::new(),
        )
        .await
        .unwrap();
    assert!(matches!(
        registry.registered_intent(None).await.unwrap().plugins["fixture"].source(),
        Some(CodeSource::Factory)
    ));
}

struct PausedRegistration {
    entered: tokio::sync::Notify,
    resume: tokio::sync::Notify,
}

#[async_trait]
impl Runtime for PausedRegistration {
    async fn load(&self, bytes: &[u8], _settings: &PluginSettings) -> Result<Loaded, LoadError> {
        if bytes == COMPOSER_BYTES {
            return Ok(composer_loaded(Arc::new(TestComposer)));
        }
        if bytes == b"paused" {
            self.entered.notify_one();
            self.resume.notified().await;
        }
        let provider = ScriptedProvider::new(vec![]);
        Ok(fixture(provider.clone(), provider))
    }
}

#[tokio::test]
async fn status_remains_available_while_the_registry_loads_a_registration() {
    let root = tempfile::tempdir().unwrap();
    let runtime = Arc::new(PausedRegistration {
        entered: tokio::sync::Notify::new(),
        resume: tokio::sync::Notify::new(),
    });
    let (store, development, registry) =
        open_following(root.path(), runtime.clone(), FACTORY_BYTES, configuration()).await;
    let baseline = registry
        .registered_intent(None)
        .await
        .unwrap()
        .registration()
        .unwrap();
    let cancel = CancellationToken::new();
    let directory = root.path().join("plugins/fixture");
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(directory.join("source.txt"), "paused").unwrap();
    retain_build(root.path(), &store, &directory, b"paused").await;
    let applying = development.apply(&registry, Initiator::Owner { reason: None }, &cancel);
    let inspecting = async {
        runtime.entered.notified().await;
        let (status, _) = development.status(&registry).await.unwrap();
        assert_eq!(status.recent_registrations[0].id, baseline.into());
        assert!(status.plugins_unreadable.is_none());
        runtime.resume.notify_one();
    };
    // Status must finish before loading is released; the deadline only bounds a deadlock.
    let (result, ()) = tokio::time::timeout(std::time::Duration::from_secs(30), async {
        tokio::join!(applying, inspecting)
    })
    .await
    .unwrap();
    assert!(result.unwrap().registered.unwrap().warnings.is_empty());
}

async fn apply_configuration(
    root: &Path,
    development: &Development,
    registry: &Registry,
    document: &serde_json::Value,
) -> enco_host::development::Applied {
    std::fs::write(root.join("config.toml"), toml::to_string(document).unwrap()).unwrap();
    development
        .apply(
            registry,
            Initiator::Owner { reason: None },
            &CancellationToken::new(),
        )
        .await
        .unwrap()
}

#[tokio::test]
async fn code_and_settings_rollbacks_survive_unrelated_registration_until_source_is_fixed() {
    let root = tempfile::tempdir().unwrap();
    let mut document = configuration();
    let (store, development, registry) = open_following(
        root.path(),
        runtime(&[FACTORY_BYTES, b"one", b"two", b"fixed"]),
        FACTORY_BYTES,
        document.clone(),
    )
    .await;
    let running = source_fixture(
        root.path(),
        &store,
        &development,
        &registry,
        "fixture",
        b"one",
    )
    .await;
    let old = running.given()[0].clone();
    promote(&registry, &named(old.id).into()).await;
    let broken = source_fixture(
        root.path(),
        &store,
        &development,
        &registry,
        "fixture",
        b"two",
    )
    .await
    .given()
    .remove(0);
    let failure = Failure {
        code: code::PLUGIN_TRAP.into(),
        message: "broken source".into(),
        retryable: false,
    };
    registry
        .report(
            &named(broken.id).into(),
            Verdict::Failed(failure.clone()),
            None,
        )
        .await
        .unwrap();
    document["owner"]["timezone"] = "Europe/Paris".into();
    let unrelated = apply_configuration(root.path(), &development, &registry, &document)
        .await
        .registered
        .unwrap();
    assert!(unrelated.registration.plugins.is_empty());
    let status = registry.status().await.unwrap();
    let plugin = status
        .plugins
        .iter()
        .find(|plugin| plugin.id == old.id.plugin)
        .unwrap();
    assert_eq!(running_code(plugin).unwrap(), CodeRef::from(named(old.id)));
    assert_eq!(
        plugin.standing,
        Standing::Registered {
            differences: vec![Difference::Code]
        }
    );
    check_failed_selection(&status.registered.plugins["fixture"], &broken, failure);
    // No reference names the registered bytes any more; they stay stored as registered code.
    let registered = ContentHash::of(b"two");
    store.artifact(&registered).await.unwrap();

    // New settings run with the registered code, not with what recovery left running.
    document["plugin"] = serde_json::json!({"fixture": {"config": {"label": "settings"}}});
    let settings = apply_configuration(root.path(), &development, &registry, &document)
        .await
        .registered
        .unwrap()
        .given()
        .remove(0);
    check_settings_retry(&registry, &settings, broken.id.registration, registered).await;
    registry.rollback().await.unwrap();
    let activation = plugin_status(&registry, old.id.plugin)
        .await
        .running
        .activation()
        .unwrap()
        .clone();
    assert_eq!(
        activation.reference.code(),
        CodeRef::from(named(old.id)).code
    );

    document["run"] = serde_json::json!({"max_rounds": 31});
    let unrelated = apply_configuration(root.path(), &development, &registry, &document)
        .await
        .registered
        .unwrap();
    assert!(unrelated.registration.plugins.is_empty());
    check_running_source_and_repair(root.path(), &store, &development, &registry, &running).await;
}

/// New settings run with the registered code also when it follows the host: recovery left this
/// node on the bytes of an earlier registration, and the settings do not reuse them.
#[tokio::test]
async fn new_settings_follow_the_host_when_the_registered_code_does() {
    let root = tempfile::tempdir().unwrap();
    let mut document = configuration();
    let (store, development, registry) = open_following(
        root.path(),
        runtime(&[FACTORY_BYTES, b"one"]),
        FACTORY_BYTES,
        document.clone(),
    )
    .await;
    let earlier = source_fixture(
        root.path(),
        &store,
        &development,
        &registry,
        "fixture",
        b"one",
    )
    .await
    .given()
    .remove(0);
    promote(&registry, &named(earlier.id).into()).await;
    // The directory goes and settings come: the plugin follows the host again, on trial.
    std::fs::remove_dir_all(root.path().join("plugins/fixture")).unwrap();
    document["plugin"] = serde_json::json!({"fixture": {"config": {"label": "first"}}});
    let following = apply_configuration(root.path(), &development, &registry, &document)
        .await
        .registered
        .unwrap()
        .given()
        .remove(0);
    assert_eq!(following.code, Some(CodeChoice::Factory));
    let on_trial = running_code(&plugin_status(&registry, earlier.id.plugin).await).unwrap();
    let failure = Failure {
        code: code::PLUGIN_TRAP.into(),
        message: "broken settings".into(),
        retryable: false,
    };
    registry
        .report(&on_trial, Verdict::Failed(failure), None)
        .await
        .unwrap();
    assert_eq!(
        running_code(&plugin_status(&registry, earlier.id.plugin).await).unwrap(),
        CodeRef::from(named(earlier.id))
    );

    document["plugin"]["fixture"]["config"]["label"] = "second".into();
    let settings = apply_configuration(root.path(), &development, &registry, &document)
        .await
        .registered
        .unwrap()
        .given()
        .remove(0);
    assert_eq!(settings.code, None);
    assert_eq!(
        running_code(&plugin_status(&registry, earlier.id.plugin).await)
            .unwrap()
            .code,
        PluginCode::Generation {
            registration: settings.id.registration,
            factory: Some(ContentHash::of(FACTORY_BYTES)),
        }
    );
}

/// `settings` chose no code, and this node runs them with the bytes `registered` of the source
/// directory the registration `chosen_by` chose.
async fn check_settings_retry(
    registry: &Registry,
    settings: &GivenCode,
    chosen_by: RegistrationId,
    registered: ContentHash,
) {
    assert_eq!(settings.code, None);
    let retried = plugin_status(registry, settings.id.plugin).await;
    assert_eq!(
        running_code(&retried).unwrap(),
        CodeRef::from(named(settings.id))
    );
    let activation = retried.running.activation().unwrap();
    assert_eq!(activation.artifact, registered);
    assert!(matches!(
        activation.source,
        CodeSource::Directory { registration, .. } if registration == chosen_by
    ));
}

/// The registered layer selects `broken`, which this node records failed with `failure`.
fn check_failed_selection(registered: &RegisteredPlugin, broken: &GivenCode, failure: Failure) {
    let selected = registered.selected.as_ref().unwrap();
    let intended = selected.registration;
    assert_eq!(intended, broken.id.registration);
    assert!(matches!(
        selected.source,
        CodeSource::Directory { registration, .. } if registration == intended
    ));
    let here = registered.here.as_ref().unwrap();
    assert_eq!(
        here.reference,
        PluginActivation::Generation {
            registration: intended,
            factory: None,
        }
    );
    assert_eq!(here.health, Some(Health::Failed { failure }));
}

/// Status leads from the rolled-back code to the registration that holds its source.
async fn check_running_source_and_repair(
    root: &Path,
    store: &SqliteStore,
    development: &Development,
    registry: &Registry,
    running: &Registered,
) {
    let old = &running.given()[0];
    let status = registry.status().await.unwrap();
    let plugin = status
        .plugins
        .iter()
        .find(|plugin| plugin.id == old.id.plugin)
        .unwrap();
    let activation = plugin.running.activation().unwrap();
    assert_eq!(
        activation.reference.code(),
        CodeRef::from(named(old.id)).code
    );
    assert_eq!(
        plugin.standing,
        Standing::Registered {
            differences: vec![Difference::Code, Difference::Settings]
        }
    );
    let supplier = running.registration.id;
    assert!(matches!(
        activation.source,
        CodeSource::Directory { registration, .. } if registration == supplier
    ));
    development
        .rewind(
            registry,
            enco_host::development::RewindArguments {
                registration: supplier.into(),
                paths: Some(vec!["plugins/fixture".parse().unwrap()]),
                overwrite: false,
            },
            &CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(
        std::fs::read(root.join("plugins/fixture/source.txt")).unwrap(),
        b"one"
    );
    let fixed = source_fixture(root, store, development, registry, "fixture", b"fixed")
        .await
        .given()
        .remove(0);
    assert_eq!(
        fixed.settings.config,
        serde_json::json!({"label": "settings"})
    );
    assert_eq!(
        plugin_status(registry, old.id.plugin).await.standing,
        Standing::Registered {
            differences: vec![]
        }
    );
}

#[tokio::test]
async fn settings_use_registered_names_while_running_names_remain_reserved() {
    let root = tempfile::tempdir().unwrap();
    let mut document = configuration();
    let (store, development, registry) = open_following(
        root.path(),
        runtime(&[FACTORY_BYTES, b"a", b"c"]),
        FACTORY_BYTES,
        document.clone(),
    )
    .await;
    let old = source_fixture(root.path(), &store, &development, &registry, "a", b"a")
        .await
        .given()
        .remove(0);
    let cancel = CancellationToken::new();
    development
        .rename(
            &registry,
            &"a".parse().unwrap(),
            &"b".parse().unwrap(),
            Initiator::Owner { reason: None },
            &cancel,
        )
        .await
        .unwrap();
    registry.rollback().await.unwrap();
    let (grouped, _) = development.status(&registry).await.unwrap();
    let running = grouped.plugins["b"].running.as_ref().unwrap();
    assert_eq!(
        running.standing,
        Standing::Registered {
            differences: vec![Difference::Name {
                running: "a".parse().unwrap()
            }]
        }
    );
    assert_eq!(
        grouped.plugins["b"].registered.as_ref().unwrap().plugin.id,
        old.id.plugin
    );
    assert!(!grouped.plugins.contains_key("a"));

    reject_settings_for_running_name(root.path(), &development, &registry, &mut document).await;

    document["plugin"] = serde_json::json!({"b": {"config": {"label": "registered name"}}});
    let settings = apply_configuration(root.path(), &development, &registry, &document)
        .await
        .registered
        .unwrap();
    assert_eq!(settings.given()[0].id.plugin, old.id.plugin);
    let plugin = plugin_status(&registry, old.id.plugin).await;
    assert_eq!(plugin.running.name().map(PluginName::as_str), Some("a"));
    let activation = plugin.running.activation().unwrap();
    assert_eq!(activation.settings.config["label"], "registered name");
    // New settings keep the source of the bytes they reuse.
    assert!(matches!(
        activation.source,
        CodeSource::Directory { registration, .. } if registration == old.id.registration
    ));
    source_fixture(root.path(), &store, &development, &registry, "c", b"c").await;
    let taken: PluginName = "a".parse().unwrap();
    let collision = development
        .rename(
            &registry,
            &"c".parse().unwrap(),
            &taken,
            Initiator::Owner { reason: None },
            &cancel,
        )
        .await
        .err()
        .unwrap();
    assert!(matches!(&*collision.error,
        DevelopmentError::Registry(RegistryError::Rejected(causes))
        if matches!(causes.as_slice(), [Cause::NameTaken { name }] if *name == taken)));
    assert_eq!(collision.code(), code::PLUGIN_REJECTED);
    assert_eq!(
        collision.next().first,
        [Step::Fix(FixTarget::Name { name: taken })]
    );
    assert!(root.path().join("plugins/c").is_dir());
}

async fn reject_settings_for_running_name(
    root: &std::path::Path,
    development: &Development,
    registry: &Registry,
    document: &mut serde_json::Value,
) {
    let baseline = registry
        .registered_intent(None)
        .await
        .unwrap()
        .registration()
        .unwrap();
    document["plugin"] = serde_json::json!({"a": {"config": {"label": "wrong name"}}});
    std::fs::write(
        root.join("config.toml"),
        toml::to_string(&document).unwrap(),
    )
    .unwrap();
    let failed = development
        .apply(
            registry,
            Initiator::Owner { reason: None },
            &CancellationToken::new(),
        )
        .await
        .err()
        .unwrap();
    assert!(matches!(&*failed.error,
        DevelopmentError::Registry(RegistryError::Rejected(causes))
        if matches!(causes.as_slice(), [Cause::SettingsWithoutPlugin { plugin }] if plugin.as_str() == "a")));
    assert_eq!(
        registry
            .registered_intent(None)
            .await
            .unwrap()
            .registration()
            .unwrap(),
        baseline
    );
    let rename = rename_request(baseline, "a", "unused");
    assert!(matches!(
        registry.check(rename).await,
        Err(RegistryError::UnknownPlugin(_))
    ));
}

/// A request that renames `name` to `to`, and does nothing else, on the registration `base`.
fn rename_request(base: RegistrationId, name: &str, to: &str) -> RegistrationRequest {
    RegistrationRequest {
        initiator: Initiator::Owner { reason: None },
        base: Some(base),
        configuration: None,
        plugins: [(
            name.parse().unwrap(),
            PluginRequest::Rename(to.parse().unwrap()),
        )]
        .into(),
        instructions: Default::default(),
    }
}

async fn plugin_status(registry: &Registry, id: PluginId) -> PluginStatus {
    registry
        .status()
        .await
        .unwrap()
        .plugins
        .into_iter()
        .find(|plugin| plugin.id == id)
        .unwrap()
}

#[tokio::test]
async fn unrelated_host_registration_does_not_recreate_a_rolled_back_reused_name() {
    let root = tempfile::tempdir().unwrap();
    let mut document = configuration();
    let (store, development, registry) = open_following(
        root.path(),
        runtime(&[FACTORY_BYTES, b"x", b"y"]),
        FACTORY_BYTES,
        document.clone(),
    )
    .await;
    let x = source_fixture(root.path(), &store, &development, &registry, "custom", b"x")
        .await
        .given()
        .remove(0);
    promote(&registry, &named(x.id).into()).await;
    std::fs::remove_dir_all(root.path().join("plugins/custom")).unwrap();
    development
        .apply(
            &registry,
            Initiator::Owner { reason: None },
            &CancellationToken::new(),
        )
        .await
        .unwrap();
    let y = source_fixture(root.path(), &store, &development, &registry, "custom", b"y")
        .await
        .given()
        .remove(0);
    assert_ne!(x.id.plugin, y.id.plugin);
    registry.rollback().await.unwrap();
    registry.rollback().await.unwrap();
    document["owner"]["timezone"] = "Europe/Paris".into();
    let unrelated = apply_configuration(root.path(), &development, &registry, &document)
        .await
        .registered
        .unwrap();
    assert!(unrelated.registration.plugins.is_empty());
    let restored = plugin_status(&registry, x.id.plugin).await;
    assert_eq!(running_code(&restored).unwrap(), CodeRef::from(named(x.id)));
    assert_eq!(
        restored.running.name().map(PluginName::as_str),
        Some("custom")
    );
    let removed = plugin_status(&registry, y.id.plugin).await;
    assert!(matches!(removed.running, Running::Stopped));
}

/// The causes for which the registry refused the operation `failed`.
#[expect(
    clippy::panic,
    reason = "any other failure fails the test with what was returned"
)]
fn refusal(failed: &enco_host::development::Failed) -> &[Cause] {
    match &*failed.error {
        DevelopmentError::Registry(RegistryError::Rejected(causes)) => causes,
        other => panic!("expected a refusal, got {other}"),
    }
}

/// Register what the home holds, which is to be refused.
async fn refused_apply(
    development: &Development,
    registry: &Registry,
) -> enco_host::development::Failed {
    let (owner, cancel) = (Initiator::Owner { reason: None }, CancellationToken::new());
    let applied = development.apply(registry, owner, &cancel).await;
    applied.err().unwrap()
}

/// Rename the plugin `name` to `to` as the owner does.
async fn rename(
    development: &Development,
    registry: &Registry,
    name: &PluginName,
    to: &PluginName,
) -> Result<Registered, enco_host::development::Failed> {
    let (owner, cancel) = (Initiator::Owner { reason: None }, CancellationToken::new());
    development.rename(registry, name, to, owner, &cancel).await
}

fn write_configuration(root: &Path, document: &serde_json::Value) {
    std::fs::write(root.join("config.toml"), toml::to_string(document).unwrap()).unwrap();
}

/// What a registration says is the same from every node, so new code comes with the registered
/// settings and not with those the owner's rollback left running on this one.
#[tokio::test]
async fn new_code_takes_the_registered_settings_after_the_owner_rolled_them_back() {
    let root = tempfile::tempdir().unwrap();
    let mut document = configuration();
    let (store, development, registry) = open_following(
        root.path(),
        runtime(&[FACTORY_BYTES, b"one", b"two"]),
        FACTORY_BYTES,
        document.clone(),
    )
    .await;
    let source = async |bytes: &[u8]| {
        let registered = source_fixture(root.path(), &store, &development, &registry, "a", bytes);
        registered.await.given().remove(0)
    };
    let first = source(b"one").await;
    promote(&registry, &named(first.id).into()).await;
    document["plugin"] = serde_json::json!({"a": {"config": {"label": "registered"}}});
    apply_configuration(root.path(), &development, &registry, &document).await;
    registry.rollback().await.unwrap();
    let rolled_back = plugin_status(&registry, first.id.plugin).await;
    let settings = &rolled_back.running.activation().unwrap().settings;
    assert_eq!(*settings, PluginSettings::default());

    let second = source(b"two").await;
    assert!(matches!(second.code, Some(CodeChoice::Directory(_))));
    assert_eq!(second.settings.config["label"], "registered");
    let running = plugin_status(&registry, first.id.plugin).await;
    let settings = &running.running.activation().unwrap().settings;
    assert_eq!(settings.config["label"], "registered");
}

#[tokio::test]
async fn a_plugin_goes_together_with_its_settings() {
    let root = tempfile::tempdir().unwrap();
    let mut document = configuration();
    document["plugin"] = serde_json::json!({"a": {"config": {"label": "own"}}});
    let (_, development, registry) = open_with_plugin(root.path(), &document).await;
    std::fs::remove_dir_all(root.path().join("plugins/a")).unwrap();
    let left = refused_apply(&development, &registry).await;
    assert!(matches!(refusal(&left),
        [Cause::SettingsWithoutPlugin { plugin }] if plugin.as_str() == "a"));
    document.as_object_mut().unwrap().remove("plugin");
    let removed = apply_configuration(root.path(), &development, &registry, &document).await;
    let removed = removed.registered.unwrap().registration;
    assert!(removed.configuration.is_some());
    assert!(removed.plugins.values().eq([&PluginChange::Removed]));
}

/// The owner's rollback leaves this node on a configuration that does not name the plugin; the
/// registered one, which other nodes run, does, in an endpoint nothing uses yet.
#[tokio::test]
async fn a_plugin_the_registered_configuration_names_is_neither_renamed_nor_removed() {
    let root = tempfile::tempdir().unwrap();
    let mut document = configuration();
    let (_, development, registry) = open_with_plugin(root.path(), &document).await;
    document["endpoint"]["spare"] = document["endpoint"]["reply"].clone();
    document["endpoint"]["spare"]["plugin"] = "a".into();
    apply_configuration(root.path(), &development, &registry, &document).await;
    registry.rollback().await.unwrap();

    let named = |failed: &enco_host::development::Failed| {
        matches!(refusal(failed), [Cause::UnknownPlugin { entry, plugin }]
            if entry.to_string() == "endpoint spare" && plugin.as_str() == "a")
    };
    let (name, to): (PluginName, PluginName) = ("a".parse().unwrap(), "b".parse().unwrap());
    let renamed = rename(&development, &registry, &name, &to).await;
    let renamed = renamed.err().unwrap();
    assert!(named(&renamed));
    assert!(root.path().join("plugins/a").is_dir());
    // The rename reads what is registered, so what repairs it is registered first.
    let repair = Step::Fix(FixTarget::Endpoint {
        name: "spare".into(),
    });
    let again = Step::Call(CallStep::Rename { name, to });
    assert_eq!(
        renamed.next().first,
        [repair, Step::Call(CallStep::Register), again]
    );
    std::fs::remove_dir_all(root.path().join("plugins/a")).unwrap();
    assert!(named(&refused_apply(&development, &registry).await));
}

/// The owner rolled back to a configuration that a stricter host still takes; the registered one
/// it does not take, and what registers no configuration does not read that one.
#[tokio::test]
async fn a_host_that_cannot_interpret_the_registered_configuration_registers_the_rest() {
    let root = tempfile::tempdir().unwrap();
    let mut document = configuration();
    let runtime = runtime(&[FACTORY_BYTES, b"one"]);
    let deps = |store| registry_deps(store, runtime.clone(), FACTORY_BYTES);
    let (store, development, registry) = open_following(
        root.path(),
        runtime.clone(),
        FACTORY_BYTES,
        document.clone(),
    )
    .await;
    document["profile"]["default"]["tools"] = serde_json::json!(enco_host::LIFELINE);
    apply_configuration(root.path(), &development, &registry, &document).await;
    registry.rollback().await.unwrap();
    drop(registry);

    // It requires one tool more of the profiles that ask for its lifeline, and reserves a name
    // more, which it registers as it starts.
    let mut deps = deps(store.clone());
    deps.lifeline.push("another".into());
    let provider = ScriptedProvider::new(vec![]);
    with_extra(&mut deps, &runtime, fixture(provider.clone(), provider));
    let (development, registry) =
        open_home(root.path(), store.clone(), deps, document.clone()).await;
    let intent = registry.registered_intent(None).await.unwrap();
    assert!(intent.plugins["extra"].selected.is_some());

    let owner = root.path().join("AGENTS.md");
    std::fs::write(owner, "Written after the rollback.\n").unwrap();
    let code = source_fixture(root.path(), &store, &development, &registry, "a", b"one").await;
    assert_eq!(code.given().len(), 1);
    assert_eq!(code.registration.instructions.len(), 1);
}

/// An earlier host took a channel table that this one does not interpret. The table may name any
/// plugin, so it is repaired before a plugin gives up its name.
#[tokio::test]
async fn a_name_is_kept_while_a_table_that_may_hold_it_is_not_interpreted() {
    let root = tempfile::tempdir().unwrap();
    let mut document = configuration();
    document["channel"] = serde_json::json!({"chat": {"plugin": "a"}});
    let store = Arc::new(open_store(root.path()).await);
    let runtime = runtime(&[FACTORY_BYTES, b"one", b"two"]);
    let deps = || registry_deps(store.clone(), runtime.clone(), FACTORY_BYTES);
    let mut earlier = deps();
    for owner in &mut earlier.owners {
        owner.declare = |_, _| Ok(TableDeclaration::default());
    }
    let (development, registry) =
        open_home(root.path(), store.clone(), earlier, document.clone()).await;
    source_fixture(root.path(), &store, &development, &registry, "a", b"one").await;
    drop(registry);

    let (development, registry) =
        open_home(root.path(), store.clone(), deps(), document.clone()).await;
    let other = source_fixture(
        root.path(),
        &store,
        &development,
        &registry,
        "other",
        b"two",
    );
    assert_eq!(other.await.given().len(), 1);

    let unread = |failed: &enco_host::development::Failed| matches!(refusal(failed), [Cause::Table { error, .. }] if error.table == "channel");
    let (name, to): (PluginName, PluginName) = ("a".parse().unwrap(), "b".parse().unwrap());
    let renamed = rename(&development, &registry, &name, &to).await;
    let renamed = renamed.err().unwrap();
    assert!(unread(&renamed));
    let repair = Step::Fix(FixTarget::Table {
        scope: Scope::Space,
        name: "channel".into(),
    });
    let again = Step::Call(CallStep::Rename { name, to });
    assert_eq!(
        renamed.next().first,
        [repair, Step::Call(CallStep::Register), again]
    );
    std::fs::remove_dir_all(root.path().join("plugins/a")).unwrap();
    assert!(unread(&refused_apply(&development, &registry).await));

    // One registration repairs the table and removes the plugin.
    document.as_object_mut().unwrap().remove("channel");
    let removed = apply_configuration(root.path(), &development, &registry, &document).await;
    let removed = removed.registered.unwrap().registration;
    assert!(removed.plugins.values().eq([&PluginChange::Removed]));
}

/// The owner rolled back a rename, so the plugin registered as `b` runs here as `a`.
#[tokio::test]
async fn a_configuration_names_plugins_as_they_are_registered() {
    let root = tempfile::tempdir().unwrap();
    let mut document = configuration();
    let (_, development, registry) = open_with_plugin(root.path(), &document).await;
    let (name, to) = ("a".parse().unwrap(), "b".parse().unwrap());
    rename(&development, &registry, &name, &to).await.unwrap();
    registry.rollback().await.unwrap();

    // Settings that do not load are repaired where they are: under the registered name.
    document["plugin"] = serde_json::json!({"b": {"config": {"label": "rejected"}}});
    write_configuration(root.path(), &document);
    let rejected = refused_apply(&development, &registry).await;
    assert!(matches!(refusal(&rejected),
        [Cause::Load { plugin, candidate: Proposed::Settings, .. }] if plugin.as_str() == "b"));

    // The name it runs under here is known to no other node.
    document.as_object_mut().unwrap().remove("plugin");
    document["endpoint"]["reply"]["plugin"] = "a".into();
    write_configuration(root.path(), &document);
    let unregistered = refused_apply(&development, &registry).await;
    assert!(matches!(refusal(&unregistered),
        [Cause::UnknownPlugin { plugin, .. }] if plugin.as_str() == "a"));
}

/// Open a home whose first registration holds `document` and the plugin `a`, which takes no
/// settings labelled `rejected`.
async fn open_with_plugin(
    root: &Path,
    document: &serde_json::Value,
) -> (Arc<SqliteStore>, Arc<Development>, Arc<Registry>) {
    let store = Arc::new(open_store(root).await);
    let directory = root.join("plugins/a");
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(directory.join("source.txt"), b"own").unwrap();
    retain_build(root, &store, &directory, b"own").await;
    let deps = registry_deps(store.clone(), Arc::new(Labelled), FACTORY_BYTES);
    let (development, registry) = open_home(root, store.clone(), deps, document.clone()).await;
    let intent = registry.registered_intent(None).await.unwrap();
    let plugin = intent.plugins["a"].selected.as_ref().unwrap();
    promote(
        &registry,
        &CodeRef::from(named(GenerationId {
            registration: plugin.registration,
            plugin: intent.plugins["a"].id,
        })),
    )
    .await;
    (store, development, registry)
}

/// Every component serves every configured use, and takes any settings but those labelled
/// `rejected`.
struct Labelled;

#[async_trait]
impl Runtime for Labelled {
    async fn load(&self, bytes: &[u8], settings: &PluginSettings) -> Result<Loaded, LoadError> {
        if bytes == COMPOSER_BYTES {
            return Ok(composer_loaded(Arc::new(TestComposer)));
        }
        let label = settings.config.get("label");
        if label.is_some_and(|label| label == "rejected") {
            return Err(LoadError::Settings("the label is rejected".into()));
        }
        let provider = ScriptedProvider::new(vec![reply("probe")]);
        Ok(fixture(provider.clone(), provider))
    }
}
