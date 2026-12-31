//! A host with other factory code: references move to it without a registration, and names it
//! newly reserves enter by one.
#![expect(clippy::unwrap_used, reason = "test helpers fail by panicking")]
use crate::support::*;
use async_trait::async_trait;
use enco_core::*;
use enco_host::{
    FullNodeStore,
    development::Development,
    status::{
        AttentionKind, CallStep, Divergence, FixTarget, GenerationFailure, OwnerAction, Status,
        Step,
    },
};
use enco_kernel::*;
use serde_json::json;
use std::{path::Path, sync::Arc};
use tokio_util::sync::CancellationToken;

/// Opens the home on a host that ships `fixture` and `composer` as factory code.
async fn open_on(
    root: &Path,
    store: &Arc<FullNodeStore>,
    runtime: &Arc<ScriptedRuntime>,
    (fixture, composer): (&'static [u8], &'static [u8]),
    document: &serde_json::Value,
) -> (Arc<Development>, Arc<Registry>) {
    let mut deps = registry_deps(store.clone(), runtime.clone(), fixture);
    deps.factory[1].artifact = composer;
    open_home(root, store.clone(), deps, document.clone()).await
}

fn served() -> Loaded {
    let provider = ScriptedProvider::new(vec![]);
    fixture(provider.clone(), provider)
}

/// A runtime that loads fixtures `one` and `two`, and composers `c1` and `c2`.
fn two_hosts() -> Arc<ScriptedRuntime> {
    let runtime = Arc::new(ScriptedRuntime::default());
    for bytes in [b"one" as &[u8], b"two"] {
        runtime.insert(bytes, served());
    }
    for bytes in [b"c1" as &[u8], b"c2"] {
        runtime.insert(bytes, composer_loaded(Arc::new(TestComposer)));
    }
    runtime
}

async fn plugin(registry: &Registry, name: &str) -> PluginStatus {
    registry
        .status()
        .await
        .unwrap()
        .plugins
        .into_iter()
        .find(|plugin| plugin.name.as_str() == name)
        .unwrap()
}

async fn reference(registry: &Registry, name: &str) -> PluginActivation {
    running_activation(&plugin(registry, name).await)
        .unwrap()
        .reference
}

async fn promote(registry: &Registry, code: CodeRef) {
    for _ in 0..TRIAL_CALLS {
        registry.report(&code, Verdict::Ok, None).await.unwrap();
    }
}

async fn registrations(registry: &Registry) -> usize {
    registry.history(None, 10).await.unwrap().len()
}

async fn apply(
    root: &Path,
    development: &Development,
    registry: &Registry,
    document: &serde_json::Value,
) -> Result<enco_host::development::Applied, Box<enco_host::development::Failed>> {
    std::fs::write(root.join("config.toml"), toml::to_string(document).unwrap()).unwrap();
    development
        .apply(
            registry,
            Initiator::Owner { reason: None },
            &CancellationToken::new(),
        )
        .await
}

/// Status as the owner reads it, through a kernel over `registry`.
async fn status(
    root: &Path,
    store: &Arc<FullNodeStore>,
    development: &Arc<Development>,
    registry: &Arc<Registry>,
) -> Status {
    let background = background_commands(store, root);
    let deps = kernel_deps_with(
        root,
        store.clone(),
        registry.clone(),
        None,
        Some(development.clone()),
        background.clone(),
    )
    .await;
    let kernel = Kernel::start(deps).await.unwrap();
    let status = current_status(root, development, &kernel, store, &background).await;
    kernel.shutdown().await.unwrap();
    status
}

fn factory(bytes: &[u8]) -> Option<ContentHash> {
    Some(ContentHash::of(bytes))
}

#[tokio::test]
async fn other_factory_code_moves_settings_through_trial_and_a_failed_trial_is_not_retried() {
    let root = tempfile::tempdir().unwrap();
    let runtime = two_hosts();
    // The kernel that reads the status may answer the notice with the code it rolled back to.
    let provider = ScriptedProvider::new(vec![reply("noted")]);
    runtime.insert(b"one", fixture(provider.clone(), provider));
    let mut document = configuration();
    document["plugin"] = json!({"fixture": {"config": {"label": "kept"}}});
    let store = Arc::new(open_store(root.path()).await);
    let (_, registry) = open_on(root.path(), &store, &runtime, (b"one", b"c1"), &document).await;
    let first = latest_registration(&registry).await;
    let on_one = PluginActivation::Generation {
        registration: first,
        factory: factory(b"one"),
    };
    assert_eq!(reference(&registry, "fixture").await, on_one);
    let fixture_id = plugin(&registry, "fixture").await.id;
    let code = |reference: PluginActivation| CodeRef {
        plugin: fixture_id,
        code: reference.code(),
    };
    promote(&registry, code(on_one)).await;
    drop(registry);

    let (development, registry) =
        open_on(root.path(), &store, &runtime, (b"two", b"c2"), &document).await;
    assert_eq!(registrations(&registry).await, 1);
    // Factory code run as itself moves directly; it is never on trial.
    let composer = running_activation(&plugin(&registry, COMPOSER).await)
        .unwrap()
        .clone();
    assert_eq!(
        composer.reference.code(),
        PluginCode::Factory {
            artifact: ContentHash::of(b"c2")
        }
    );
    assert_eq!(composer.health, None);
    // Settings on new factory code are another thing to try.
    let fixture = plugin(&registry, "fixture").await;
    let on_two = PluginActivation::Generation {
        registration: first,
        factory: factory(b"two"),
    };
    assert_eq!(running_activation(&fixture).unwrap().reference, on_two);
    assert_eq!(
        running_activation(&fixture).unwrap().health,
        Some(Health::Trial)
    );
    assert_eq!(fixture.rollback_target, Some(on_one));
    assert_eq!(fixture.differences, vec![]);

    let session = root_named(&store, "notice").await;
    let failure = Failure {
        code: code::PLUGIN_TRAP.into(),
        message: "fixture trap".into(),
        retryable: false,
    };
    registry
        .report(
            &code(on_two),
            Verdict::Failed(failure.clone()),
            Some(session.id),
        )
        .await
        .unwrap();
    assert_eq!(reference(&registry, "fixture").await, on_one);
    let pending = store.pending(session.id).await.unwrap();
    let EventBody::PluginRolledBack { rollback, .. } = &pending[0].body else {
        panic!("a rollback leaves a notice");
    };
    // The failed code is this host's, and the code that replaces it another host's.
    assert_eq!(rollback.from, code(on_two).generation().unwrap());
    assert_eq!(rollback.to, Some(on_one.code()));
    // Status says the same, and the next step is the owner's or a take-over, not a source fix.
    let status = status(root.path(), &store, &development, &registry).await;
    assert_host_switch_failure(&status, (on_one, on_two));
    drop(development);

    catch_up(&registry).await.unwrap();
    assert_eq!(reference(&registry, "fixture").await, on_one);
    drop(registry);
    let (_, registry) = open_on(root.path(), &store, &runtime, (b"two", b"c2"), &document).await;
    assert_eq!(reference(&registry, "fixture").await, on_one);
    assert_eq!(registrations(&registry).await, 1);
}

/// `status` reports that this host's factory code failed where another host's runs, with the
/// same settings.
fn assert_host_switch_failure(
    status: &Status,
    (on_one, on_two): (PluginActivation, PluginActivation),
) {
    let rolled_back = status
        .attention()
        .into_iter()
        .find(|item| matches!(item.kind, AttentionKind::RolledBack { .. }))
        .unwrap();
    assert!(matches!(
        rolled_back.kind,
        AttentionKind::RolledBack {
            running,
            registered,
            cause: GenerationFailure::Factory { .. },
            ..
        } if running == on_one && registered == on_two
    ));
    let name: PluginName = "fixture".parse().unwrap();
    assert_eq!(
        rolled_back.next.first,
        [Step::AskOwner(OwnerAction::FactoryCode {
            name: name.clone()
        })]
    );
    assert_eq!(
        rolled_back.next.alternative.unwrap()[0],
        Step::Call(CallStep::TakeOver { name })
    );
}

#[tokio::test]
async fn rolling_back_the_settings_after_a_host_switch_lands_on_this_hosts_factory_code() {
    let root = tempfile::tempdir().unwrap();
    let runtime = two_hosts();
    let mut document = configuration();
    let store = Arc::new(open_store(root.path()).await);
    let (development, registry) =
        open_on(root.path(), &store, &runtime, (b"one", b"c1"), &document).await;
    document["plugin"] = json!({"fixture": {"config": {"label": "settings"}}});
    let settings = apply(root.path(), &development, &registry, &document)
        .await
        .unwrap()
        .registered()
        .unwrap()
        .registration
        .id;
    let on_one = PluginActivation::Generation {
        registration: settings,
        factory: factory(b"one"),
    };
    let fixture_id = plugin(&registry, "fixture").await.id;
    promote(
        &registry,
        CodeRef {
            plugin: fixture_id,
            code: on_one.code(),
        },
    )
    .await;
    drop((development, registry));

    let (_, registry) = open_on(root.path(), &store, &runtime, (b"two", b"c2"), &document).await;
    assert_eq!(
        reference(&registry, "fixture").await,
        PluginActivation::Generation {
            registration: settings,
            factory: factory(b"two"),
        }
    );
    assert_eq!(
        plugin(&registry, "fixture").await.rollback_target,
        Some(on_one)
    );
    assert_eq!(registry.rollback().await.unwrap().registration, settings);
    let itself = PluginActivation::Factory {
        artifact: ContentHash::of(b"two"),
        registration: None,
    };
    assert_eq!(reference(&registry, "fixture").await, itself);
    catch_up(&registry).await.unwrap();
    assert_eq!(reference(&registry, "fixture").await, itself);
    drop(registry);
    let (_, registry) = open_on(root.path(), &store, &runtime, (b"two", b"c2"), &document).await;
    assert_eq!(reference(&registry, "fixture").await, itself);
}

/// The rows of `status` say whose factory code runs: the fixture's is another host's, the
/// composer's this host's.
fn assert_rows_name_whose_factory_code_runs(status: &Status) {
    let units = &status.development.plugins;
    let fixture = &units[&"fixture".parse::<PluginName>().unwrap()];
    assert_eq!(fixture.factory(), factory(b"new"));
    assert_eq!(
        running_code(fixture.running.as_ref().unwrap())
            .unwrap()
            .code
            .factory(),
        factory(b"old")
    );
    let composer = &units[&COMPOSER.parse::<PluginName>().unwrap()];
    assert_eq!(
        running_code(composer.running.as_ref().unwrap())
            .unwrap()
            .code
            .factory(),
        composer.factory()
    );
    let page = status.document(None);
    assert!(running_cell(&page, "fixture").starts_with("another host's factory code"));
    assert!(running_cell(&page, COMPOSER).starts_with("this host's factory code"));
}

/// The running cell of `name`'s row in the status page.
fn running_cell<'a>(page: &'a str, name: &str) -> &'a str {
    page.lines()
        .find(|line| line.starts_with(&format!("| `plugins/{name}`")))
        .unwrap()
        .split(" | ")
        .nth(1)
        .unwrap()
}

/// A fixture whose composer accepts the one option `option`, and whose provider gives `replies`.
#[tokio::test]
async fn a_declined_alignment_is_taken_by_the_registration_that_repairs_it() {
    let root = tempfile::tempdir().unwrap();
    let runtime = Arc::new(ScriptedRuntime::default());
    runtime.insert(b"old", composing("style", vec![]));
    // Only this host's code answers the one call that probes the endpoint the repair adds.
    runtime.insert(b"new", composing("mood", vec![reply("probed")]));
    runtime.insert(COMPOSER_BYTES, composer_loaded(Arc::new(TestComposer)));
    let mut document = configuration();
    // With settings the fixture is a generation, so its code on this host is loaded only as a
    // candidate until it is aligned.
    document["plugin"] = json!({"fixture": {"config": {"label": "kept"}}});
    document["profile"]["default"]["composer"] =
        json!({"plugin": "fixture", "options": {"style": "quiet"}});
    let store = Arc::new(open_store(root.path()).await);
    let (_, registry) = open_on(
        root.path(),
        &store,
        &runtime,
        (b"old", COMPOSER_BYTES),
        &document,
    )
    .await;
    let old = reference(&registry, "fixture").await;
    drop(registry);

    // Only the earlier host's code takes the options the profile gives the fixture.
    let (development, registry) = open_on(
        root.path(),
        &store,
        &runtime,
        (b"new", COMPOSER_BYTES),
        &document,
    )
    .await;
    assert_eq!(reference(&registry, "fixture").await, old);
    let declined = registry.status().await.unwrap().declined_alignment.unwrap();
    assert_eq!(declined.plugins, ["fixture".parse::<PluginName>().unwrap()]);
    assert!(matches!(
        declined.causes.as_slice(),
        [Cause::Use {
            target: ConfigEntry::Composer { .. },
            ..
        }]
    ));
    // Status reports it once, with the steps its causes call for, not as a code divergence.
    let status = status(root.path(), &store, &development, &registry).await;
    let attention = status.attention();
    let reported = attention
        .iter()
        .find(|item| matches!(item.kind, AttentionKind::AlignmentDeclined { .. }))
        .unwrap();
    assert_eq!(
        reported.next.first.last(),
        Some(&Step::Call(CallStep::Register))
    );
    assert!(!attention.iter().any(|item| matches!(
        item.kind,
        AttentionKind::Diverged {
            divergence: Divergence::Code { .. },
            ..
        }
    )));
    assert_rows_name_whose_factory_code_runs(&status);
    // A registration that does not touch it is not blocked by it.
    document["owner"]["timezone"] = "Europe/Paris".into();
    apply(root.path(), &development, &registry, &document)
        .await
        .unwrap();
    assert_eq!(reference(&registry, "fixture").await, old);

    // The repair is valid only on this host's code: its composer options, and a new endpoint
    // whose probe only that code answers.
    document["profile"]["default"]["composer"]["options"] = json!({"mood": "calm"});
    document["endpoint"]["second"] = document["endpoint"]["reply"].clone();
    document["endpoint"]["second"]["model"] = "second".into();
    document["profile"]["default"]["reply"] = json!(["reply", "second"]);
    let repaired = apply(root.path(), &development, &registry, &document)
        .await
        .unwrap()
        .registered()
        .unwrap();
    assert!(repaired.unfollowed.is_none());
    assert_eq!(repaired.probes.len(), 1);
    assert_eq!(
        reference(&registry, "fixture")
            .await
            .on_factory(ContentHash::of(b"old")),
        Some(old)
    );
    assert_eq!(
        reference(&registry, "fixture").await.code().factory(),
        factory(b"new")
    );
    assert!(
        registry
            .status()
            .await
            .unwrap()
            .declined_alignment
            .is_none()
    );
}

/// A follow moves the node to the whole it was admitted for: the configuration, and the code that
/// aligns under it. When it cannot be written, the node keeps running the whole it ran.
#[tokio::test]
async fn a_configuration_and_the_code_it_lets_align_take_effect_together_or_not_at_all() {
    let root = tempfile::tempdir().unwrap();
    let runtime = Arc::new(ScriptedRuntime::default());
    // Neither code takes the options the other one does.
    runtime.insert(b"old", composing("style", vec![]));
    runtime.insert(b"new", composing("mood", vec![]));
    runtime.insert(COMPOSER_BYTES, composer_loaded(Arc::new(TestComposer)));
    let mut document = configuration();
    document["plugin"] = json!({"fixture": {"config": {"label": "kept"}}});
    document["profile"]["default"]["composer"] =
        json!({"plugin": "fixture", "options": {"style": "quiet"}});
    let store = Arc::new(open_store(root.path()).await);
    let old: (&[u8], &[u8]) = (b"old", COMPOSER_BYTES);
    let (_, registry) = open_on(root.path(), &store, &runtime, old, &document).await;
    drop(registry);
    let new: (&[u8], &[u8]) = (b"new", COMPOSER_BYTES);
    let (development, registry) = open_on(root.path(), &store, &runtime, new, &document).await;
    let runs = async || {
        let code = reference(&registry, "fixture").await.code();
        (registry.view().config.registration, code.factory())
    };
    let before = runs().await;
    assert_eq!(before.1, factory(b"old"));

    let sql = rusqlite::Connection::open(root.path().join("enco.db")).unwrap();
    sql.execute_batch("CREATE TRIGGER refuse_move BEFORE UPDATE ON plugins BEGIN SELECT RAISE(FAIL, 'move unavailable'); END").unwrap();
    document["profile"]["default"]["composer"]["options"] = json!({"mood": "calm"});
    let repaired = apply(root.path(), &development, &registry, &document)
        .await
        .unwrap()
        .registered()
        .unwrap();
    assert!(repaired.unfollowed.is_some());
    assert_eq!(runs().await, before);
    let status = registry.status().await.unwrap();
    assert_eq!(status.followed, before.0);
    assert_eq!(status.behind.unwrap().latest, repaired.registration.id);

    sql.execute_batch("DROP TRIGGER refuse_move").unwrap();
    catch_up(&registry).await.unwrap();
    assert_eq!(runs().await, (repaired.registration.id, factory(b"new")));
    let fixture = plugin(&registry, "fixture").await;
    let running = running_activation(&fixture).unwrap();
    assert_eq!(running.health, Some(Health::Trial));
}

/// A host that also reserves `extra`, whose factory code loads as `loaded`.
#[tokio::test]
async fn startup_registers_a_name_a_later_host_reserves() {
    let root = tempfile::tempdir().unwrap();
    let runtime = two_hosts();
    let document = configuration();
    let store = Arc::new(open_store(root.path()).await);
    let (_, registry) = open_on(root.path(), &store, &runtime, (b"one", b"c1"), &document).await;
    drop(registry);
    let mut deps = registry_deps(store.clone(), runtime.clone(), b"one");
    deps.factory[1].artifact = b"c1";
    with_extra(&mut deps, &runtime, served());
    let (_, registry) = open_home(root.path(), store.clone(), deps, document).await;
    let latest = registry.history(None, 2).await.unwrap();
    assert_eq!(latest.len(), 2);
    assert_eq!(latest[0].initiator, Initiator::Host);
    assert_eq!(
        reference(&registry, "extra").await,
        PluginActivation::Factory {
            artifact: ContentHash::of(b"extra"),
            registration: Some(latest_registration(&registry).await),
        }
    );
}

#[tokio::test]
async fn a_rejected_new_reserved_name_stays_unregistered_and_the_next_apply_carries_it() {
    let root = tempfile::tempdir().unwrap();
    let runtime = two_hosts();
    // The home has a plugin of its own, which exports the tool the later host's new plugin
    // exports too.
    runtime.insert(b"own", with_lookup());
    let document = configuration();
    let store = Arc::new(open_store(root.path()).await);
    let (development, registry) =
        open_on(root.path(), &store, &runtime, (b"one", b"c1"), &document).await;
    source_fixture(root.path(), &store, &development, &registry, "own", b"own").await;
    let registered = registrations(&registry).await;
    drop((development, registry));
    let mut deps = registry_deps(store.clone(), runtime.clone(), b"one");
    deps.factory[1].artifact = b"c1";
    with_extra(&mut deps, &runtime, with_lookup());
    let (development, registry) =
        open_home(root.path(), store.clone(), deps, document.clone()).await;
    assert_eq!(registrations(&registry).await, registered);
    let extra = &registry.registered_intent(None).await.unwrap().plugins["extra"];
    assert!(extra.selected.is_none());
    let status = status(root.path(), &store, &development, &registry).await;
    let unregistered = status
        .attention()
        .into_iter()
        .find(|item| {
            matches!(&item.kind, AttentionKind::FactoryUnregistered { path }
                if path.to_string() == "plugins/extra")
        })
        .unwrap();
    assert_eq!(unregistered.next.first, [Step::Call(CallStep::Register)]);
    let error = apply(root.path(), &development, &registry, &document)
        .await
        .err()
        .unwrap();
    assert!(matches!(
        error.common(),
        Some(enco_host::development::CommonError::Registry(RegistryError::Rejected(causes)))
            if matches!(causes.as_slice(), [Cause::ToolConflict { tool, plugins }]
                if tool == "lookup" && plugins.iter().map(PluginName::as_str).eq(["extra", "own"]))
    ));
    // Neither comes first, and `extra` has no directory in the home to fix: the step names both.
    let conflict = FixTarget::Tool {
        name: "lookup".into(),
        plugins: vec!["extra".parse().unwrap(), "own".parse().unwrap()],
    };
    assert_eq!(
        error.next().first,
        [Step::Fix(conflict), Step::Call(CallStep::Register)]
    );
}

#[tokio::test]
async fn switching_back_to_a_host_whose_code_is_healthy_here_moves_without_a_trial() {
    let root = tempfile::tempdir().unwrap();
    let runtime = two_hosts();
    let mut document = configuration();
    document["plugin"] = json!({"fixture": {"config": {"label": "kept"}}});
    let store = Arc::new(open_store(root.path()).await);
    let (_, registry) = open_on(root.path(), &store, &runtime, (b"one", b"c1"), &document).await;
    let first = latest_registration(&registry).await;
    let on = |bytes: &[u8]| PluginActivation::Generation {
        registration: first,
        factory: factory(bytes),
    };
    let fixture_id = plugin(&registry, "fixture").await.id;
    let code = |reference: PluginActivation| CodeRef {
        plugin: fixture_id,
        code: reference.code(),
    };
    promote(&registry, code(on(b"one"))).await;
    drop(registry);
    let (_, registry) = open_on(root.path(), &store, &runtime, (b"two", b"c2"), &document).await;
    promote(&registry, code(on(b"two"))).await;
    drop(registry);

    // The owner goes back to the earlier host.
    let (_, registry) = open_on(root.path(), &store, &runtime, (b"one", b"c1"), &document).await;
    let fixture = plugin(&registry, "fixture").await;
    let running = running_activation(&fixture).unwrap();
    assert_eq!(running.reference, on(b"one"));
    assert_eq!(running.health, Some(Health::Healthy));
    assert_eq!(fixture.rollback_target, Some(on(b"two")));
    assert_eq!(registrations(&registry).await, 1);
}

#[tokio::test]
async fn rolling_back_a_directory_after_a_host_switch_settles_on_this_hosts_factory_code() {
    let root = tempfile::tempdir().unwrap();
    let runtime = two_hosts();
    runtime.insert(b"dir", served());
    let mut document = configuration();
    document["plugin"] = json!({"fixture": {"config": {"label": "kept"}}});
    let store = Arc::new(open_store(root.path()).await);
    let (_, registry) = open_on(root.path(), &store, &runtime, (b"one", b"c1"), &document).await;
    let first = latest_registration(&registry).await;
    let on = |bytes: &[u8]| PluginActivation::Generation {
        registration: first,
        factory: factory(bytes),
    };
    let fixture_id = plugin(&registry, "fixture").await.id;
    let code = |reference: PluginActivation| CodeRef {
        plugin: fixture_id,
        code: reference.code(),
    };
    promote(&registry, code(on(b"one"))).await;
    let directory = submit(&registry, source_request(&store, "fixture", b"dir").await)
        .await
        .unwrap()
        .registration
        .id;
    assert_eq!(
        plugin(&registry, "fixture").await.rollback_target,
        Some(on(b"one"))
    );
    drop(registry);

    let (_, registry) = open_on(root.path(), &store, &runtime, (b"two", b"c2"), &document).await;
    let rollback = registry.rollback().await.unwrap();
    assert_eq!(rollback.registration, directory);
    // The earlier settings move on to this host's factory code in the same operation.
    let restored = rollback
        .plugins
        .iter()
        .find(|plugin| plugin.id == fixture_id)
        .unwrap();
    assert_eq!(restored.active, Some(on(b"two")));
    assert_eq!(restored.rollback_target, Some(on(b"one")));
    let fixture = plugin(&registry, "fixture").await;
    assert_eq!(
        running_activation(&fixture).unwrap().health,
        Some(Health::Trial)
    );

    // Its trial failing returns it to the same settings on the other host's bytes, to stay.
    let failure = Failure {
        code: code::PLUGIN_TRAP.into(),
        message: "fixture trap".into(),
        retryable: false,
    };
    registry
        .report(&code(on(b"two")), Verdict::Failed(failure), None)
        .await
        .unwrap();
    assert_eq!(reference(&registry, "fixture").await, on(b"one"));
    catch_up(&registry).await.unwrap();
    assert_eq!(reference(&registry, "fixture").await, on(b"one"));
}

/// A host like the one `open_on` gives with `(b"one", b"c1")`, but with no factory code for the
/// fixture.
fn without_fixture(store: &Arc<FullNodeStore>, runtime: &Arc<ScriptedRuntime>) -> RegistryDeps {
    let mut deps = registry_deps(store.clone(), runtime.clone(), b"one");
    deps.factory[1].artifact = b"c1";
    deps.factory
        .retain(|plugin| plugin.name.as_str() != "fixture");
    deps
}

#[tokio::test]
async fn a_registration_this_host_cannot_follow_leaves_the_node_running_what_it_ran() {
    let root = tempfile::tempdir().unwrap();
    let runtime = two_hosts();
    runtime.insert(b"dir", served());
    let document = configuration();
    let store = Arc::new(open_store(root.path()).await);
    let (_, registry) = open_on(root.path(), &store, &runtime, (b"one", b"c1"), &document).await;
    submit(&registry, source_request(&store, "fixture", b"dir").await)
        .await
        .unwrap();
    let ran = reference(&registry, "fixture").await;
    let fixture_id = plugin(&registry, "fixture").await.id;
    drop(registry);
    // Another node registers that the fixture follows the host; this one has not followed it.
    let follows = PluginChange::Code {
        code: CodeChoice::Factory,
        settings: PluginSettings::default(),
    };
    let follow = plugin_registration(&store, [(fixture_id, follows)]).await;
    assert!(matches!(
        store.register(CommandId::new(), &follow).await.unwrap(),
        RegistrationDecision::Accepted { .. }
    ));

    let deps = without_fixture(&store, &runtime);
    let (development, registry) = open_home(root.path(), store.clone(), deps, document).await;
    assert_eq!(reference(&registry, "fixture").await, ran);
    assert!(matches!(
        registry.status().await.unwrap().behind.map(|behind| behind.reason),
        Some(RegistryError::FactoryNotShipped(name)) if name.as_str() == "fixture"
    ));
    assert_eq!(store.unfollowed().await.unwrap().len(), 1);
    // A restart of this host would fail the same way: what repairs it is another host.
    let status = status(root.path(), &store, &development, &registry).await;
    let behind = status
        .attention()
        .into_iter()
        .find(|item| matches!(item.kind, AttentionKind::Behind { .. }))
        .unwrap();
    assert_eq!(
        behind.next.first,
        [Step::AskOwner(OwnerAction::ShipFactoryCode {
            name: "fixture".parse().unwrap()
        })]
    );
    // Another try leaves the node where it was, and the registered layer is the latest all the
    // same.
    assert!(catch_up(&registry).await.is_err());
    let registered = registry.registered_intent(None).await.unwrap();
    assert_eq!(registered.registration(), Some(follow.id));
    assert!(matches!(
        registry.status().await.unwrap().behind.map(|behind| behind.reason),
        Some(RegistryError::FactoryNotShipped(name)) if name.as_str() == "fixture"
    ));
    assert_eq!(store.unfollowed().await.unwrap().len(), 1);
    assert_eq!(reference(&registry, "fixture").await, ran);
}

#[tokio::test]
async fn a_plugin_following_a_host_that_ships_none_keeps_running_and_asks_for_a_host() {
    let root = tempfile::tempdir().unwrap();
    let runtime = two_hosts();
    let document = configuration();
    let store = Arc::new(open_store(root.path()).await);
    let (_, registry) = open_on(root.path(), &store, &runtime, (b"one", b"c1"), &document).await;
    let ran = reference(&registry, "fixture").await;
    drop(registry);

    let deps = without_fixture(&store, &runtime);
    let (development, registry) = open_home(root.path(), store.clone(), deps, document).await;
    assert_eq!(reference(&registry, "fixture").await, ran);
    let name: PluginName = "fixture".parse().unwrap();
    let registered = &registry.registered_intent(None).await.unwrap().plugins[&name];
    assert!(registered.selected.is_some() && registered.here.is_none());
    let status = status(root.path(), &store, &development, &registry).await;
    let reported = status
        .attention()
        .into_iter()
        .find(|item| matches!(item.kind, AttentionKind::FactoryNotShipped { .. }))
        .unwrap();
    assert_eq!(
        reported.next.first,
        [Step::AskOwner(OwnerAction::ShipFactoryCode { name })]
    );
    let page = status.document(None);
    assert!(running_cell(&page, "fixture").starts_with("another host's factory code"));
}

/// The fixture as a host ships it while its code has a place for the secret `legacy`, which
/// the owner may map.
fn taking_a_legacy_secret() -> Loaded {
    let mut loaded = served();
    loaded.credentials = vec![fixed_credential("legacy", false)];
    loaded
}

/// A credential the code sends to one fixed origin.
fn fixed_credential(name: &str, required: bool) -> Credential {
    Credential {
        name: name.into(),
        required,
        placements: vec![Placement {
            origin: Some("https://service.example".into()),
            location: Location::Header(HeaderPlacement {
                name: "authorization".into(),
                prefix: "Bearer ".into(),
            }),
        }],
    }
}

/// A home whose fixture follows host `one` with settings that ran there, and the fixture's
/// reference on that host.
async fn settings_healthy_on_one(
    root: &Path,
    store: &Arc<FullNodeStore>,
    runtime: &Arc<ScriptedRuntime>,
    document: &serde_json::Value,
) -> PluginActivation {
    let (_, registry) = open_on(root, store, runtime, (b"one", b"c1"), document).await;
    let on_one = reference(&registry, "fixture").await;
    let code = CodeRef {
        plugin: plugin(&registry, "fixture").await.id,
        code: on_one.code(),
    };
    promote(&registry, code).await;
    on_one
}

/// The health, on this node, of the code the fixture is registered to run.
async fn registered_health(registry: &Registry) -> Option<Health> {
    let name: PluginName = "fixture".parse().unwrap();
    let intent = registry.registered_intent(None).await.unwrap();
    intent.plugins[&name].here.as_ref().unwrap().health.clone()
}

#[tokio::test]
async fn settings_move_to_this_hosts_code_when_the_code_they_ran_on_cannot_load_here() {
    let root = tempfile::tempdir().unwrap();
    let mut document = configuration();
    document["plugin"] = json!({"fixture": {"config": {"label": "kept"}}});
    let store = Arc::new(open_store(root.path()).await);
    let on_one = settings_healthy_on_one(root.path(), &store, &two_hosts(), &document).await;

    // This host loads neither the fixture nor the composer the earlier host shipped.
    let runtime = Arc::new(ScriptedRuntime::default());
    runtime.insert(b"two", served());
    runtime.insert(b"c2", composer_loaded(Arc::new(TestComposer)));
    let (_, registry) = open_on(root.path(), &store, &runtime, (b"two", b"c2"), &document).await;
    let fixture = plugin(&registry, "fixture").await;
    let running = running_activation(&fixture).unwrap();
    assert_eq!(
        Some(running.reference),
        on_one.on_factory(ContentHash::of(b"two"))
    );
    assert_eq!(running.settings.config["label"], "kept");
    assert_eq!(running.health, Some(Health::Trial));
    assert_eq!(
        reference(&registry, COMPOSER).await.code().factory(),
        factory(b"c2")
    );
    assert_eq!(registrations(&registry).await, 1);
}

#[tokio::test]
async fn settings_that_run_on_neither_hosts_code_here_fail_and_hold_nothing_else_back() {
    let root = tempfile::tempdir().unwrap();
    // The earlier host's fixture takes the secret the settings map.
    let earlier = two_hosts();
    earlier.insert(b"one", taking_a_legacy_secret());
    let mut document = configuration();
    document["plugin"] = json!({"fixture": {
        "config": {"label": "kept"},
        "secrets": {"legacy": "LEGACY_TOKEN"},
    }});
    let store = Arc::new(open_store(root.path()).await);
    let on_one = settings_healthy_on_one(root.path(), &store, &earlier, &document).await;
    let on_two = on_one.on_factory(ContentHash::of(b"two")).unwrap();

    // This host loads nothing the earlier host shipped, and its fixture has no place for that
    // secret any more: the settings do not fit it, while it runs as itself.
    let runtime = Arc::new(ScriptedRuntime::default());
    runtime.insert(b"two", served());
    runtime.insert(b"c2", composer_loaded(Arc::new(TestComposer)));
    let (development, registry) =
        open_on(root.path(), &store, &runtime, (b"two", b"c2"), &document).await;
    // The fixture runs this host's code as itself, and the settings are what failed.
    let itself = PluginActivation::Factory {
        artifact: ContentHash::of(b"two"),
        registration: None,
    };
    assert_eq!(reference(&registry, "fixture").await, itself);
    assert!(matches!(
        registered_health(&registry).await,
        Some(Health::Failed { failure }) if failure.code == code::PLUGIN_LOAD
    ));
    // The composer moved all the same, and nothing is left declined.
    assert_eq!(
        reference(&registry, COMPOSER).await.code().factory(),
        factory(b"c2")
    );
    let status = status(root.path(), &store, &development, &registry).await;
    assert!(status.development.declined_alignment.is_none());
    assert_settings_failed(&status, itself, on_two);
    assert_eq!(registrations(&registry).await, 1);
}

#[tokio::test]
async fn a_host_whose_factory_code_does_not_run_as_itself_does_not_start() {
    let root = tempfile::tempdir().unwrap();
    let runtime = two_hosts();
    // With empty settings this fixture leaves a secret it requires unmapped, and that pair is
    // what recovery and safe mode would fall back on.
    let mut requiring = served();
    requiring.credentials = vec![fixed_credential("token", true)];
    runtime.insert(b"one", requiring);
    let store = Arc::new(open_store(root.path()).await);
    let mut deps = registry_deps(store.clone(), runtime, b"one");
    deps.factory[1].artifact = b"c1";
    let opened = open_registry(deps, configuration_request(&store, configuration()).await).await;
    assert!(matches!(
        opened,
        Err(RegistryError::Rejected(causes))
            if matches!(causes.as_slice(), [Cause::Load { plugin, error: LoadError::Settings(_), .. }]
                if plugin.as_str() == "fixture")
    ));
}

/// `status` reports that the registered settings failed and `running` runs instead, and asks
/// for the settings to be fixed.
fn assert_settings_failed(
    status: &Status,
    running: PluginActivation,
    registered: PluginActivation,
) {
    let rolled_back = status
        .attention()
        .into_iter()
        .find(|item| matches!(item.kind, AttentionKind::RolledBack { .. }))
        .unwrap();
    assert!(matches!(
        rolled_back.kind,
        AttentionKind::RolledBack {
            running: now,
            registered: selected,
            cause: GenerationFailure::Settings { .. },
            ..
        } if now == running && selected == registered
    ));
    let name = "fixture".parse().unwrap();
    assert!(
        rolled_back
            .next
            .first
            .contains(&Step::Fix(FixTarget::PluginSettings { name }))
    );
}

#[tokio::test]
async fn settings_that_fail_their_trial_on_this_hosts_factory_code_are_what_failed() {
    let root = tempfile::tempdir().unwrap();
    let mut document = configuration();
    document["plugin"] = json!({"fixture": {"config": {"label": "tried"}}});
    let store = Arc::new(open_store(root.path()).await);
    let (development, registry) = open_on(
        root.path(),
        &store,
        &two_hosts(),
        (b"one", b"c1"),
        &document,
    )
    .await;
    let tried = reference(&registry, "fixture").await;
    let code = CodeRef {
        plugin: plugin(&registry, "fixture").await.id,
        code: tried.code(),
    };
    let failure = Failure {
        code: code::PLUGIN_TRAP.into(),
        message: "fixture trap".into(),
        retryable: false,
    };
    registry
        .report(&code, Verdict::Failed(failure), None)
        .await
        .unwrap();
    // The same host's factory code runs as itself, so the host's code is not what failed.
    let itself = PluginActivation::Factory {
        artifact: ContentHash::of(b"one"),
        registration: None,
    };
    assert_eq!(reference(&registry, "fixture").await, itself);
    let status = status(root.path(), &store, &development, &registry).await;
    assert_settings_failed(&status, itself, tried);
}

struct Silent;

#[async_trait]
impl Tools for Silent {
    async fn call(
        &self,
        _ctx: CallContext,
        _spec: &ToolSpec,
        _args: serde_json::Map<String, serde_json::Value>,
    ) -> Outcome {
        Outcome::ok(json!(null))
    }
}

/// A fixture that also exports the tool `lookup`.
fn with_lookup() -> Loaded {
    let mut loaded = served();
    loaded.tools = Some(LoadedTools {
        specs: vec![ToolSpec {
            name: "lookup".into(),
            description: "Fixture lookup".into(),
            input_schema: InputSchema::parse(&json!({
                "type": "object", "properties": {}, "additionalProperties": false
            }))
            .unwrap(),
            effect: Effect::ReadOnly,
        }],
        adapter: Arc::new(Silent),
    });
    loaded
}

#[tokio::test]
async fn aligning_is_admitted_against_the_code_a_followed_registration_brought() {
    let root = tempfile::tempdir().unwrap();
    let runtime = two_hosts();
    // This host's fixture exports a tool the home's own plugin exports too.
    runtime.insert(b"two", with_lookup());
    for bytes in [b"first" as &[u8], b"second"] {
        runtime.insert(bytes, with_lookup());
    }
    let document = configuration();
    let store = Arc::new(open_store(root.path()).await);
    let (_, registry) = open_on(root.path(), &store, &runtime, (b"one", b"c1"), &document).await;
    submit(&registry, source_request(&store, "own", b"first").await)
        .await
        .unwrap();
    let ran = reference(&registry, "fixture").await;
    let own = plugin(&registry, "own").await.id;
    drop(registry);

    let (_, registry) = open_on(root.path(), &store, &runtime, (b"two", b"c2"), &document).await;
    assert_eq!(reference(&registry, "fixture").await, ran);
    // Another node registers new code for the plugin; this node follows it with nothing handed
    // over, and loads it before it asks again whether the fixture may move.
    let second = PluginChange::Code {
        code: source_code(&store, b"second").await,
        settings: PluginSettings::default(),
    };
    let brought = plugin_registration(&store, [(own, second)]).await;
    assert!(matches!(
        store.register(CommandId::new(), &brought).await.unwrap(),
        RegistrationDecision::Accepted { .. }
    ));
    catch_up(&registry).await.unwrap();

    let own = plugin(&registry, "own").await;
    assert_eq!(
        running_activation(&own).unwrap().reference.registration(),
        Some(brought.id)
    );
    assert!(matches!(own.running, Running::Serving { .. }));
    assert_eq!(reference(&registry, "fixture").await, ran);
    let declined = registry.status().await.unwrap().declined_alignment.unwrap();
    assert!(
        declined
            .causes
            .iter()
            .any(|cause| matches!(cause, Cause::ToolConflict { tool, .. } if tool == "lookup"))
    );
}
