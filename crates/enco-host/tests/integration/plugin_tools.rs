#![expect(clippy::unwrap_used, reason = "test helpers fail by panicking")]
use crate::support;

use async_trait::async_trait;
use enco_core::*;
use enco_host::*;
use enco_kernel::*;
use serde_json::{Value, json};
use std::{
    path::Path,
    sync::{Arc, Mutex},
};
use support::*;
use tokio::sync::Barrier;
use tokio_util::sync::CancellationToken;

fn spec(name: &str, label: &str, effect: Effect) -> ToolSpec {
    ToolSpec {
        name: name.into(),
        description: format!("Fixture {label}"),
        input_schema: InputSchema::parse(&json!({
            "type": "object",
            "properties": {"label": {"type": "string"}},
            "additionalProperties": false,
        }))
        .unwrap(),
        effect,
    }
}

struct ConfiguredRuntime {
    provider: Arc<ScriptedProvider>,
}

#[async_trait]
impl Runtime for ConfiguredRuntime {
    async fn load(&self, bytes: &[u8], settings: &PluginSettings) -> Result<Loaded, LoadError> {
        if bytes == COMPOSER_BYTES {
            return Ok(composer_loaded(Arc::new(TestComposer)));
        }
        let label = settings.config["label"]
            .as_str()
            .unwrap_or("factory")
            .to_owned();
        let mut loaded = fixture(self.provider.clone(), self.provider.clone());
        // Settings may map `service`, so the component declares it at a fixed origin.
        loaded.credentials = vec![Credential {
            placements: vec![Placement {
                origin: Some("https://service.test".into()),
                location: Location::Header(HeaderPlacement {
                    name: "authorization".into(),
                    prefix: "Bearer ".into(),
                }),
            }],
            ..credential(false)
        }];
        loaded.tools = Some(LoadedTools {
            specs: vec![spec(
                settings.config["tool"].as_str().unwrap_or(match bytes {
                    b"other" | b"other trap" => "other_read",
                    b"native" => "fs_read",
                    _ => "fixture_read",
                }),
                &label,
                Effect::ReadOnly,
            )],
            adapter: Arc::new(Echo {
                label,
                trap: bytes.ends_with(b"trap"),
            }),
        });
        Ok(loaded)
    }
}

struct Echo {
    label: String,
    trap: bool,
}

#[async_trait]
impl Tools for Echo {
    async fn call(
        &self,
        _ctx: CallContext,
        _spec: &ToolSpec,
        _args: serde_json::Map<String, Value>,
    ) -> Outcome {
        if self.trap {
            Outcome::Failed { failure: fault() }
        } else {
            Outcome::Ok {
                images: Vec::new(),
                outgoing: None,
                value: self.label.clone().into(),
            }
        }
    }
}

fn fault() -> Failure {
    Failure {
        code: code::PLUGIN_TRAP.into(),
        message: "fixture trap".into(),
        retryable: false,
    }
}

async fn tool_kernel(root: &Path, loaded: Loaded) -> Kernel {
    let (development, registry, store) =
        scripted_home(root, factory_runtime(loaded), configuration(), vec![]).await;
    Kernel::start(kernel_deps(root, store, registry, None, Some(development)).await)
        .await
        .unwrap()
}

async fn send(kernel: &Kernel) -> Vec<Entry> {
    let session = kernel.open_session("main").await.unwrap();
    let mut rx = kernel.subscribe(session.id).await.unwrap();
    kernel
        .submit(session.id, EventId::new(), "work".into(), Vec::new())
        .await
        .unwrap();
    finish(&mut rx).await
}

fn plugin_code(registry: &Registry) -> CodeRef {
    registry
        .view()
        .exports
        .completion(&fixture_endpoint("fixture"), false)
        .unwrap()
        .code
}

#[tokio::test]
async fn configuration_changes_tools_at_the_next_round_and_rewind_restores_settings() {
    let root = tempfile::tempdir().unwrap();
    let provider = ScriptedProvider::new(vec![
        calls(vec![
            call("fixture_read", "{}"),
            call("self_apply", r#"{"reason":"Apply test intent"}"#),
            call("fixture_read", "{}"),
        ]),
        calls(vec![call("fixture_read", "{}")]),
        reply("done"),
    ]);
    let runtime = Arc::new(ConfiguredRuntime {
        provider: provider.clone(),
    });
    let mut document = configuration();
    document["plugin"] =
        json!({"fixture": {"config": {"label": "old"}, "secrets": {"service": "OLD_KEY"}}});
    let (development, registry, store) =
        scripted_home(root.path(), runtime, document.clone(), vec![]).await;
    let initial = registry
        .registered_intent(None)
        .await
        .unwrap()
        .registration()
        .unwrap();
    let old = plugin_code(&registry);
    document["plugin"]["fixture"] =
        json!({"config": {"label": "new"}, "secrets": {"service": "NEW_KEY"}});
    std::fs::write(
        root.path().join("config.toml"),
        toml::to_string(&document).unwrap(),
    )
    .unwrap();
    let deps = kernel_deps(
        root.path(),
        store,
        registry.clone(),
        None,
        Some(development.clone()),
    )
    .await;
    let kernel = Kernel::start(deps).await.unwrap();
    let log = send(&kernel).await;
    let new = plugin_code(&registry);
    assert_ne!(old, new);
    let bound: Vec<_> = log
        .iter()
        .filter_map(|entry| match &entry.body {
            EntryBody::ToolCallStarted {
                tool,
                executor: Executor::Local { code },
                ..
            } if tool == "fixture_read" => Some(code.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(bound, [old, old, new].map(ToolCode::Plugin));
    let outputs: Vec<_> = log
        .iter()
        .filter_map(|entry| match &entry.body {
            EntryBody::ToolCallSettled {
                result: StoredOutcome { content, .. },
                ..
            } if content == "old" || content == "new" => Some(content.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(outputs, ["old", "old", "new"]);
    for (request, expected) in provider
        .requests
        .lock()
        .unwrap()
        .iter()
        .zip(["Fixture old", "Fixture new"])
    {
        assert_eq!(
            request
                .tools
                .iter()
                .find(|tool| tool.name == "fixture_read")
                .unwrap()
                .description,
            expected
        );
    }
    restore_config(initial, &registry, &development).await;
    let status = registry.status().await.unwrap();
    let restored = running_activation(&status.plugins[0]).unwrap();
    assert_eq!(restored.settings.config, json!({"label":"old"}));
    assert_eq!(restored.settings.secrets["service"].as_str(), "OLD_KEY");
    assert_eq!(status.plugins[0].differences, vec![]);
    kernel.shutdown().await.unwrap();
}

async fn restore_config(
    registration: RegistrationId,
    registry: &Registry,
    development: &development::Development,
) {
    development
        .rewind(
            registry,
            development::RewindArguments {
                registration: registration.into(),
                paths: Some(vec![IntentPath::Configuration]),
                overwrite: false,
            },
            &CancellationToken::new(),
        )
        .await
        .unwrap();
    development
        .apply(
            registry,
            Initiator::Owner { reason: None },
            &CancellationToken::new(),
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn failed_code_with_nothing_earlier_stops_later_calls_all_the_same() {
    let root = tempfile::tempdir().unwrap();
    let provider = ScriptedProvider::new(vec![
        calls(vec![
            call("other_read", "{}"),
            call("fs_write", r#"{"path":"barrier.txt","content":"written"}"#),
            call("other_read", "{}"),
        ]),
        reply("done"),
    ]);
    let runtime = Arc::new(ConfiguredRuntime { provider });
    let (development, registry, store) =
        scripted_home(root.path(), runtime, configuration(), vec![]).await;
    // A first registration of a plugin the host does not ship: nothing earlier can run.
    let broken = source_fixture(
        root.path(),
        &store,
        &development,
        &registry,
        "other",
        b"other trap",
    )
    .await
    .given()
    .remove(0)
    .id;
    let kernel = Kernel::start(
        kernel_deps(
            root.path(),
            store,
            registry.clone(),
            None,
            Some(development),
        )
        .await,
    )
    .await
    .unwrap();
    let log = send(&kernel).await;
    let failures: Vec<_> = log
        .iter()
        .filter_map(|entry| match &entry.body {
            EntryBody::ToolCallSettled {
                result:
                    StoredOutcome {
                        outcome: Settlement::Failed { failure },
                        ..
                    },
                ..
            } => Some(failure),
            _ => None,
        })
        .collect();
    assert_eq!(
        failures
            .iter()
            .map(|failure| failure.code.as_str())
            .collect::<Vec<_>>(),
        [code::PLUGIN_TRAP, code::PLUGIN_ROLLED_BACK]
    );
    assert!(failures[1].message.contains("nothing earlier can run"));
    assert_eq!(
        log.iter()
            .filter(|entry| matches!(&entry.body,
                EntryBody::ToolCallStarted { executor: Executor::Local { code: ToolCode::Plugin(code) }, .. } if *code == CodeRef::from(named(broken))
            ))
            .count(),
        1
    );
    kernel.shutdown().await.unwrap();
}

#[tokio::test]
async fn failed_bound_code_stops_later_calls_until_the_next_round() {
    let root = tempfile::tempdir().unwrap();
    let provider = ScriptedProvider::new(vec![
        calls(vec![
            call("fixture_read", "{}"),
            call("fs_write", r#"{"path":"barrier.txt","content":"written"}"#),
            call("fixture_read", "{}"),
        ]),
        calls(vec![call("fixture_read", "{}")]),
        reply("done"),
    ]);
    let runtime = Arc::new(ConfiguredRuntime { provider });
    let (development, registry, store) =
        scripted_home(root.path(), runtime, configuration(), vec![]).await;
    let factory = plugin_code(&registry);
    let broken = source_fixture(
        root.path(),
        &store,
        &development,
        &registry,
        "fixture",
        b"trap",
    )
    .await
    .given()
    .remove(0)
    .id;
    let kernel = Kernel::start(
        kernel_deps(
            root.path(),
            store,
            registry.clone(),
            None,
            Some(development),
        )
        .await,
    )
    .await
    .unwrap();
    let log = send(&kernel).await;
    let failures: Vec<_> = log
        .iter()
        .filter_map(|entry| match &entry.body {
            EntryBody::ToolCallSettled {
                result:
                    StoredOutcome {
                        outcome: Settlement::Failed { failure },
                        ..
                    },
                ..
            } => Some(failure),
            _ => None,
        })
        .collect();
    assert_eq!(
        failures
            .iter()
            .map(|failure| failure.code.as_str())
            .collect::<Vec<_>>(),
        [code::PLUGIN_TRAP, code::PLUGIN_ROLLED_BACK]
    );
    // It rolled back to this host's factory code, and the text says so.
    let shipped = ContentHash::of(FACTORY_BYTES);
    assert_eq!(factory.code, PluginCode::Factory { artifact: shipped });
    let failed = CodeRef::from(named(broken)).code;
    assert!(
        failures[1]
            .message
            .contains(&described(failed, Some(shipped)))
            && failures[1]
                .message
                .contains(&described(factory.code, Some(shipped)))
    );
    assert!(log.iter().any(|entry| matches!(&entry.body, EntryBody::ToolCallSettled { result: StoredOutcome { content, .. }, .. } if content == "factory")));
    assert_eq!(
        log.iter()
            .filter(|entry| matches!(&entry.body,
                EntryBody::ToolCallStarted { executor: Executor::Local { code: ToolCode::Plugin(code) }, .. } if *code == CodeRef::from(named(broken))
            ))
            .count(),
        1
    );
    assert_eq!(plugin_code(&registry), factory);
    kernel.shutdown().await.unwrap();
}

struct Ordered {
    pair: Barrier,
    events: Mutex<Vec<String>>,
}

#[async_trait]
impl Tools for Ordered {
    async fn call(
        &self,
        _ctx: CallContext,
        _spec: &ToolSpec,
        args: serde_json::Map<String, Value>,
    ) -> Outcome {
        let label = args["label"].as_str().unwrap();
        self.events.lock().unwrap().push(format!("start:{label}"));
        if matches!(label, "a" | "b") {
            self.pair.wait().await;
        }
        self.events.lock().unwrap().push(format!("end:{label}"));
        Outcome::Ok {
            images: Vec::new(),
            outgoing: None,
            value: label.into(),
        }
    }
}

#[tokio::test]
async fn readonly_batches_overlap_and_settle_in_proposal_order_around_mutations() {
    let root = tempfile::tempdir().unwrap();
    let ordered = Arc::new(Ordered {
        pair: Barrier::new(2),
        events: Mutex::new(Vec::new()),
    });
    let proposed = vec![
        call("read", r#"{"label":"a"}"#),
        call("read", r#"{"label":"b"}"#),
        call("write", r#"{"label":"w"}"#),
        call("read", r#"{"label":"c"}"#),
    ];
    let ids: Vec<_> = proposed.iter().map(|call| call.id).collect();
    let provider = ScriptedProvider::new(vec![calls(proposed), reply("done")]);
    let mut loaded = fixture(provider.clone(), provider);
    loaded.tools = Some(LoadedTools {
        specs: vec![
            spec("read", "read", Effect::ReadOnly),
            spec("write", "write", Effect::SideEffect),
        ],
        adapter: ordered.clone(),
    });
    let kernel = tool_kernel(root.path(), loaded).await;
    let log = send(&kernel).await;
    let settled: Vec<_> = log
        .iter()
        .filter_map(|entry| match entry.body {
            EntryBody::ToolCallSettled { call, .. } => Some(call),
            _ => None,
        })
        .collect();
    assert_eq!(settled, ids);
    {
        let events = ordered.events.lock().unwrap();
        assert!(events[0].starts_with("start:") && events[1].starts_with("start:"));
        assert_eq!(&events[4..], ["start:w", "end:w", "start:c", "end:c"]);
    }
    kernel.shutdown().await.unwrap();
}

struct Cancelling {
    entered: Barrier,
    cancelled: Barrier,
    finish: Barrier,
}

#[async_trait]
impl Tools for Cancelling {
    async fn call(
        &self,
        ctx: CallContext,
        _spec: &ToolSpec,
        _args: serde_json::Map<String, Value>,
    ) -> Outcome {
        self.entered.wait().await;
        ctx.cancel.cancelled().await;
        self.cancelled.wait().await;
        self.finish.wait().await;
        Outcome::Ok {
            images: Vec::new(),
            outgoing: None,
            value: json!("quiescent"),
        }
    }
}

#[tokio::test]
async fn shutdown_signals_the_whole_batch_and_waits_for_every_settlement() {
    let root = tempfile::tempdir().unwrap();
    let waiting = Arc::new(Cancelling {
        entered: Barrier::new(3),
        cancelled: Barrier::new(3),
        finish: Barrier::new(3),
    });
    let provider = ScriptedProvider::new(vec![calls(vec![call("wait", "{}"), call("wait", "{}")])]);
    let mut loaded = fixture(provider.clone(), provider);
    loaded.tools = Some(LoadedTools {
        specs: vec![spec("wait", "wait", Effect::ReadOnly)],
        adapter: waiting.clone(),
    });
    let kernel = tool_kernel(root.path(), loaded).await;
    let session = kernel.open_session("main").await.unwrap();
    kernel
        .submit(session.id, EventId::new(), "work".into(), Vec::new())
        .await
        .unwrap();
    waiting.entered.wait().await;
    let stopped = tokio::spawn(async move {
        kernel.shutdown().await.unwrap();
        kernel
    });
    waiting.cancelled.wait().await;
    assert!(!stopped.is_finished());
    waiting.finish.wait().await;
    let kernel = stopped.await.unwrap();
    let log = kernel.log(session.id, None).await.unwrap();
    assert_eq!(
        log.iter()
            .filter(|entry| matches!(
                entry.body,
                EntryBody::ToolCallSettled {
                    result: StoredOutcome {
                        outcome: Settlement::Ok,
                        ..
                    },
                    ..
                }
            ))
            .count(),
        2
    );
    assert!(matches!(
        log.last().unwrap().body,
        EntryBody::RunEnded {
            end: RunEnd::Cancelled,
            ..
        }
    ));
}

#[tokio::test]
async fn registrations_and_configuration_reject_native_and_plugin_tool_name_conflicts() {
    let root = tempfile::tempdir().unwrap();
    let runtime = Arc::new(ConfiguredRuntime {
        provider: ScriptedProvider::new(vec![]),
    });
    let store = Arc::new(open_store(root.path()).await);
    let registry = open_registry(
        registry_deps(store.clone(), runtime, FACTORY_BYTES),
        configuration_request(&store, configuration()).await,
    )
    .await
    .unwrap();
    let mut document = configuration();
    document["plugin"] = json!({"fixture": {"config": {"tool":"fs_read"}}});
    let before = store.registry().await.unwrap();
    let reserved = |causes: Vec<Cause>, name: &str| {
        matches!(&causes[..], [Cause::ToolReserved { plugin, tool }]
            if plugin.as_str() == name && tool == "fs_read")
    };
    let request = configuration_request(&store, document.clone()).await;
    assert!(reserved(
        refused(submit(&registry, request).await),
        "fixture"
    ));
    let request = source_request(&store, "native-copy", b"native").await;
    assert!(reserved(
        refused(submit(&registry, request).await),
        "native-copy"
    ));
    assert_eq!(
        store.registry().await.unwrap().registrations,
        before.registrations
    );
    submit(&registry, source_request(&store, "other", b"other").await)
        .await
        .unwrap();
    document["plugin"]["fixture"]["config"]["tool"] = "other_read".into();
    let request = configuration_request(&store, document).await;
    let causes = refused(submit(&registry, request).await);
    assert!(conflict(&causes, "other_read", ["fixture", "other"]));
    let request = source_request(&store, "third", b"other").await;
    let causes = refused(submit(&registry, request).await);
    assert!(conflict(&causes, "other_read", ["other", "third"]));
}

/// A runtime that loads the factory's fixture, and each of `exports` as one that exports the tool
/// beside it.
fn exporting(provider: &Arc<ScriptedProvider>, exports: &[(&[u8], &str)]) -> Arc<ScriptedRuntime> {
    let runtime = Arc::new(ScriptedRuntime::default());
    runtime.insert(FACTORY_BYTES, fixture(provider.clone(), provider.clone()));
    for (bytes, tool) in exports {
        let mut loaded = fixture(provider.clone(), provider.clone());
        loaded.tools = Some(LoadedTools {
            specs: vec![spec(tool, tool, Effect::ReadOnly)],
            adapter: Arc::new(Echo {
                label: (*tool).into(),
                trap: false,
            }),
        });
        runtime.insert(bytes, loaded);
    }
    runtime
}

/// The owner rolled back a rename, so the plugin registered as `renamed` runs here as `original`:
/// its directory and settings are under the registered name.
#[tokio::test]
async fn a_tool_conflict_names_a_plugin_as_it_is_registered() {
    let root = tempfile::tempdir().unwrap();
    let store = Arc::new(open_store(root.path()).await);
    let provider = ScriptedProvider::new(vec![]);
    let runtime = exporting(
        &provider,
        &[(b"original", "shared_read"), (b"other", "shared_read")],
    );
    let registry = open_registry(
        registry_deps(store.clone(), runtime, FACTORY_BYTES),
        configuration_request(&store, configuration()).await,
    )
    .await
    .unwrap();
    submit(
        &registry,
        source_request(&store, "original", b"original").await,
    )
    .await
    .unwrap();
    let base = Some(latest_registration(&registry).await);
    let rename = PluginRequest::Rename("renamed".parse().unwrap());
    submit(
        &registry,
        RegistrationRequest {
            initiator: Initiator::Owner { reason: None },
            base,
            configuration: None,
            plugins: [("original".parse().unwrap(), rename)].into(),
            instructions: Default::default(),
        },
    )
    .await
    .unwrap();
    registry.rollback().await.unwrap();
    let request = source_request(&store, "other", b"other").await;
    let causes = refused(submit(&registry, request).await);
    assert!(conflict(&causes, "shared_read", ["other", "renamed"]));
}

/// Plugins that cannot run together are told before a real call is spent, and in the same words
/// whichever plugin the new use calls.
#[tokio::test]
async fn a_conflict_is_told_before_a_new_use_is_called() {
    let root = tempfile::tempdir().unwrap();
    let store = Arc::new(open_store(root.path()).await);
    let provider = ScriptedProvider::new(vec![]);
    let exports: [(&[u8], &str); 2] = [(b"first", "shared_read"), (b"second", "shared_read")];
    let registry = open_registry(
        registry_deps(store.clone(), exporting(&provider, &exports), FACTORY_BYTES),
        configuration_request(&store, configuration()).await,
    )
    .await
    .unwrap();
    submit(&registry, source_request(&store, "first", b"first").await)
        .await
        .unwrap();
    for called in ["first", "fixture"] {
        let mut document = configuration();
        document["endpoint"]["reply"]["plugin"] = called.into();
        document["endpoint"]["reply"]["model"] = "another".into();
        let request = RegistrationRequest {
            plugins: source_request(&store, "second", b"second").await.plugins,
            ..configuration_request(&store, document).await
        };
        let causes = refused(submit(&registry, request).await);
        assert!(
            conflict(&causes, "shared_read", ["first", "second"]),
            "{causes:?}"
        );
    }
    assert!(provider.requests.lock().unwrap().is_empty());
}

/// A failed trial leaves two plugins here exporting one tool, and another node then renames one
/// of them. This node cannot follow the rename, and still names the plugin it runs by the new
/// name, which its directory has.
#[tokio::test]
async fn a_node_that_stays_behind_a_rename_names_what_it_runs_by_the_new_name() {
    let root = tempfile::tempdir().unwrap();
    let provider = ScriptedProvider::new(vec![]);
    let exports: [(&[u8], &str); 2] = [(b"shared", "shared_read"), (b"own", "own_read")];
    let runtime = exporting(&provider, &exports);
    let (development, registry, store) =
        scripted_home(root.path(), runtime, configuration(), vec![]).await;
    let register = async |name: &str, bytes: &[u8]| {
        source_fixture(root.path(), &store, &development, &registry, name, bytes)
            .await
            .given()
            .remove(0)
            .id
    };
    let healthy = register("original", b"shared").await;
    for _ in 0..TRIAL_CALLS {
        registry
            .report(&named(healthy).into(), Verdict::Ok, None)
            .await
            .unwrap();
    }
    let failing = register("original", b"own").await;
    register("other", b"shared").await;
    registry
        .report(&named(failing).into(), Verdict::Failed(fault()), None)
        .await
        .unwrap();

    let renamed = PluginChange::Renamed {
        name: "renamed".parse().unwrap(),
    };
    let rename = plugin_registration(&store, [(failing.plugin, renamed)]).await;
    assert!(matches!(
        store.register(CommandId::new(), &rename).await.unwrap(),
        RegistrationDecision::Accepted { .. }
    ));
    catch_up(&registry).await.unwrap_err();
    let status = registry.status().await.unwrap();
    assert_eq!(status.behind.unwrap().latest, rename.id);
    for plugin in ["renamed", "other"] {
        let plugin = status.plugins.iter().find(|it| it.name.as_str() == plugin);
        assert!(
            matches!(&plugin.unwrap().running, Running::Unavailable { causes, .. }
                if conflict(causes, "shared_read", ["other", "renamed"]))
        );
    }
}

/// The causes `result` was refused for.
#[expect(
    clippy::panic,
    reason = "any other outcome fails the test with what was returned"
)]
fn refused(result: Result<Registered, RegistryError>) -> Vec<Cause> {
    match result {
        Err(RegistryError::Rejected(causes)) => causes,
        Err(error) => panic!("expected the registration to be rejected, got {error}"),
        Ok(registered) => panic!("registration {} was accepted", registered.registration.id),
    }
}

/// Whether `causes` are that `exporters` export the same `name`, and nothing else.
fn conflict<const N: usize>(causes: &[Cause], name: &str, exporters: [&str; N]) -> bool {
    matches!(causes, [Cause::ToolConflict { tool, plugins }]
        if tool == name && plugins.iter().map(PluginName::as_str).eq(exporters))
}

#[tokio::test]
async fn mechanical_rollback_excludes_both_conflicts_and_keeps_native_tools_running() {
    let root = tempfile::tempdir().unwrap();
    let provider = ScriptedProvider::new(vec![
        calls(vec![call("fs_read", r#"{"path":"repair.txt"}"#)]),
        reply("done"),
    ]);
    let exports: [(&[u8], &str); 2] = [(b"shared", "shared_read"), (b"renamed", "first_read")];
    let runtime = exporting(&provider, &exports);
    let (development, registry, store) =
        scripted_home(root.path(), runtime.clone(), configuration(), vec![]).await;
    let register = async |name: &str, bytes: &[u8]| {
        source_fixture(root.path(), &store, &development, &registry, name, bytes)
            .await
            .given()
            .remove(0)
    };
    let first = register("first", b"shared").await;
    for _ in 0..TRIAL_CALLS {
        registry
            .report(&named(first.id).into(), Verdict::Ok, None)
            .await
            .unwrap();
    }
    let renamed = register("first", b"renamed").await;
    let second = register("second", b"shared").await;
    registry
        .report(&named(renamed.id).into(), Verdict::Failed(fault()), None)
        .await
        .unwrap();
    drop(registry);
    let (development, registry) = open_home(
        root.path(),
        store.clone(),
        registry_deps(store.clone(), runtime, FACTORY_BYTES),
        configuration(),
    )
    .await;
    let status = registry.status().await.unwrap();
    for (name, generation) in [("first", first.id), ("second", second.id)] {
        let plugin = status
            .plugins
            .iter()
            .find(|plugin| plugin.name.as_str() == name)
            .unwrap();
        let Running::Unavailable {
            activation, causes, ..
        } = &plugin.running
        else {
            panic!("{name} should be selected but unavailable");
        };
        assert!(conflict(causes, "shared_read", ["first", "second"]));
        assert_eq!(
            activation.reference.code(),
            CodeRef::from(named(generation)).code
        );
    }
    let kernel =
        Kernel::start(kernel_deps(root.path(), store, registry, None, Some(development)).await)
            .await
            .unwrap();
    std::fs::write(root.path().join("workspace/repair.txt"), "repair available").unwrap();
    let log = send(&kernel).await;
    assert!(log.iter().any(|entry| matches!(&entry.body, EntryBody::ToolCallSettled { result: StoredOutcome { outcome: Settlement::Ok, content, .. }, .. } if content.contains("repair available"))));
    assert!(
        provider.requests.lock().unwrap()[0]
            .tools
            .iter()
            .all(|spec| spec.name != "shared_read")
    );
    kernel.shutdown().await.unwrap();
}

/// The Agent's call offers its registration under a command derived from the call, so what the
/// control plane decides later is found by the call.
#[tokio::test]
async fn a_self_apply_the_control_plane_did_not_decide_settles_unknown_and_is_found_by_its_call() {
    let root = tempfile::tempdir().unwrap();
    let apply = call("self_apply", r#"{"reason":"Apply test intent"}"#);
    let source = ScriptedProvider::new(vec![calls(vec![apply.clone()]), reply("done")]);
    let factory = ScriptedProvider::new(vec![]);
    let runtime = factory_runtime(fixture(factory.clone(), factory));
    runtime.insert(b"source", fixture(source.clone(), source));
    let (development, registry, store) =
        scripted_home(root.path(), runtime, configuration(), vec![]).await;
    source_fixture(
        root.path(),
        &store,
        &development,
        &registry,
        "fixture",
        b"source",
    )
    .await;
    // The home now asks for factory code again, which the Agent applies.
    std::fs::remove_dir_all(root.path().join("plugins/fixture")).unwrap();
    let sql = rusqlite::Connection::open(root.path().join("enco.db")).unwrap();
    sql.execute_batch("CREATE TRIGGER reject_registration BEFORE INSERT ON registrations BEGIN SELECT RAISE(FAIL, 'registration unavailable'); END").unwrap();
    let deps = kernel_deps(
        root.path(),
        store.clone(),
        registry,
        None,
        Some(development),
    );
    let kernel = Kernel::start(deps.await).await.unwrap();
    let entries = send(&kernel).await;
    assert!(entries.iter().any(|entry| matches!(
        &entry.body,
        EntryBody::ToolCallSettled { call, result: StoredOutcome { outcome: Settlement::Unknown { .. }, .. }, .. }
            if *call == apply.id
    )));
    sql.execute_batch("DROP TRIGGER reject_registration")
        .unwrap();
    shut_down(kernel, store).await;
    // The replica applies the command when it runs again.
    let store = open_store(root.path()).await;
    let decision = store.registration_decision(CommandId::tool_call(apply.id));
    assert!(matches!(
        decision.await.unwrap(),
        Some(RegistrationDecision::Accepted { .. })
    ));
    close(store).await;
}

#[tokio::test]
async fn self_apply_moves_the_next_attempt_and_memory_call_to_the_restored_code() {
    let root = tempfile::tempdir().unwrap();
    let previous = ScriptedProvider::new(vec![calls(vec![call(
        "self_apply",
        r#"{"reason":"Apply test intent"}"#,
    )])]);
    let restored = ScriptedProvider::new(vec![reply("factory code")]);
    *restored.embedding_failure.lock().unwrap() = Some(Failure {
        code: code::PROVIDER_NETWORK.into(),
        message: "offline".into(),
        retryable: true,
    });
    let runtime = factory_runtime(fixture(restored.clone(), restored.clone()));
    runtime.insert(b"source", fixture(previous.clone(), previous));
    let mut document = configuration();
    for name in ["reply", "compaction"] {
        document["endpoint"][name]["model"] = "per-call-model".into();
    }
    let (development, registry, store) =
        scripted_home(root.path(), runtime, document, vec![]).await;
    let previous = source_fixture(
        root.path(),
        &store,
        &development,
        &registry,
        "fixture",
        b"source",
    )
    .await
    .given()[0]
        .id;
    std::fs::remove_dir_all(root.path().join("plugins/fixture")).unwrap();
    let settings = registry.view().config.kernel.profiles["default"]
        .reply
        .iter()
        .next()
        .unwrap()
        .endpoint
        .settings
        .clone();
    let memories = open_memories(root.path(), store.clone(), registry.clone()).await;
    let kernel = Kernel::start(
        kernel_deps(
            root.path(),
            store,
            registry.clone(),
            None,
            Some(development),
        )
        .await,
    )
    .await
    .unwrap();
    let entries = send(&kernel).await;
    let starts: Vec<_> = entries
        .iter()
        .filter_map(|entry| match &entry.body {
            EntryBody::AttemptStarted {
                provider, settings, ..
            } => Some((provider, settings)),
            _ => None,
        })
        .collect();
    assert_eq!(starts.len(), 2);
    assert_eq!(*starts[0].0, CodeRef::from(named(previous)));
    assert_eq!(*starts[1].0, plugin_code(&registry));
    assert_ne!(starts[0].0, starts[1].0);
    assert!(starts.iter().all(|(_, selected)| **selected == settings));
    assert_eq!(
        restored.settings.lock().unwrap().as_slice(),
        std::slice::from_ref(&settings)
    );
    assert!(
        memories
            .recall("after", &CancellationToken::new())
            .await
            .unwrap()
            .keywords_only
            .is_some()
    );
    kernel.shutdown().await.unwrap();
}
