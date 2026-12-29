#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "helpers outside #[test] functions fail the test by panicking"
)]
use crate::support;

use async_trait::async_trait;
use enco_core::*;
use enco_host::{FullNodeStore, development::Development};
use enco_kernel::*;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use support::*;
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

// These tests simulate `kill -9` in process. The old kernel runs on its own runtime, which is
// shut down while a call blocks at an injection point; the Drop notification proves the
// in-flight future was discarded. Only then is the old kernel handle released, so no ordinary
// cancellation settles anything before a new kernel opens the same database.
struct PendingProvider {
    entered: Notify,
    dropped: Notify,
}

#[async_trait]
impl Provider for PendingProvider {
    async fn complete(
        &self,
        _: &ProviderSettings,
        _: ProviderRequest,
        _: Option<Recording>,
    ) -> Result<Answered, StoreError> {
        let _dropped = Dropped(&self.dropped);
        self.entered.notify_one();
        std::future::pending().await
    }
}

struct GatedTool {
    effect: Effect,
    entered: Notify,
    dropped: Notify,
    finished: AtomicBool,
}

#[async_trait]
impl Tool for GatedTool {
    fn code(&self) -> NativeCode {
        NativeCode {
            name: "gated-tool".into(),
            version: "test".into(),
        }
    }

    fn uses_machine(&self) -> bool {
        false
    }

    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "gated".into(),
            description: "Test operation which finishes a local write after cancellation.".into(),
            input_schema: InputSchema::empty(),
            effect: self.effect,
        }
    }

    async fn call(
        &self,
        ctx: CallContext,
        _: serde_json::Map<String, serde_json::Value>,
    ) -> Outcome {
        let _dropped = Dropped(&self.dropped);
        self.entered.notify_one();
        ctx.cancel.cancelled().await;
        self.finished.store(true, Ordering::SeqCst);
        Outcome::Ok {
            images: Vec::new(),
            outgoing: None,
            value: serde_json::json!("local write completed"),
        }
    }
}

struct GatedContext {
    entered: Notify,
    finished: AtomicBool,
}

#[async_trait]
impl ContextSource for GatedContext {
    async fn contribute(&self, query: &ContextQuery) -> Result<OfferedMemories, ContextError> {
        self.entered.notify_one();
        query.cancel.cancelled().await;
        self.finished.store(true, Ordering::SeqCst);
        Err(ContextError("cancelled".into()))
    }
}

async fn recovered(kernel: &Kernel, session: SessionId) -> Vec<Entry> {
    let mut rx = kernel.subscribe(session).await.unwrap();
    let log = kernel.log(session, None).await.unwrap();
    if !log.iter().any(|e| {
        matches!(
            e.body,
            EntryBody::RunEnded {
                end: RunEnd::Interrupted,
                ..
            }
        )
    }) {
        finish(&mut rx).await;
    }
    kernel.log(session, None).await.unwrap()
}

#[tokio::test]
async fn aborted_provider_request_is_settled_without_automatic_resumption() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().to_owned();
    let provider = Arc::new(PendingProvider {
        entered: Notify::new(),
        dropped: Notify::new(),
    });
    let remote = provider.clone();
    let worker = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let (old, _, session) = worker
        .spawn(async move {
            let (kernel, store) = kernel(&path, remote).await;
            let session = kernel.open_session("main").await.unwrap();
            kernel
                .submit(session.id, EventId::new(), "hello".into(), Vec::new())
                .await
                .unwrap();
            (kernel, store, session)
        })
        .await
        .unwrap();
    observed(&provider.entered).await;
    crash(worker).await;
    observed(&provider.dropped).await;
    drop(old);
    let next = ScriptedProvider::new(vec![reply("recovered")]);
    let (kernel, _) = kernel(dir.path(), next.clone()).await;
    let log = recovered(&kernel, session.id).await;
    assert!(log.iter().any(|entry| match &entry.body {
        EntryBody::AttemptSettled {
            result: AttemptResult::Failed { failure },
            ..
        } => failure.code == code::INTERRUPTED,
        _ => false,
    }));
    assert!(
        !log.iter()
            .any(|entry| matches!(entry.body, EntryBody::ToolCallStarted { .. }))
    );
    assert!(next.requests.lock().unwrap().is_empty());
    let mut rx = kernel.subscribe(session.id).await.unwrap();
    kernel
        .submit(session.id, EventId::new(), "continue".into(), Vec::new())
        .await
        .unwrap();
    assert!(matches!(
        finish(&mut rx).await.last().unwrap().body,
        EntryBody::RunEnded {
            end: RunEnd::Completed,
            ..
        }
    ));
    kernel.shutdown().await.unwrap();
}

#[tokio::test]
async fn recovery_distinguishes_started_effects_from_calls_never_dispatched() {
    for effect in [Effect::SideEffect, Effect::ReadOnly] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_owned();
        let tool = Arc::new(GatedTool {
            effect,
            entered: Notify::new(),
            dropped: Notify::new(),
            finished: AtomicBool::new(false),
        });
        let remote = tool.clone();
        let first = call("gated", "{}");
        let second = call("fs_write", r#"{"path":"must-not-exist","content":"wrong"}"#);
        let provider = ScriptedProvider::new(vec![calls(vec![first.clone(), second.clone()])]);
        let worker = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let (old, _, session) = worker
            .spawn(async move {
                let (kernel, store) =
                    kernel_configured(&path, provider, configuration(), vec![remote], |_| {}).await;
                let session = kernel.open_session("main").await.unwrap();
                kernel
                    .submit(session.id, EventId::new(), "two calls".into(), Vec::new())
                    .await
                    .unwrap();
                (kernel, store, session)
            })
            .await
            .unwrap();
        observed(&tool.entered).await;
        crash(worker).await;
        observed(&tool.dropped).await;
        drop(old);
        let (kernel, _) = kernel(dir.path(), ScriptedProvider::new(vec![])).await;
        let log = recovered(&kernel, session.id).await;
        let first_outcome = log
            .iter()
            .find_map(|e| match &e.body {
                EntryBody::ToolCallSettled {
                    call,
                    result:
                        StoredOutcome {
                            outcome,
                            outgoing: None,
                            ..
                        },
                    ..
                } if *call == first.id => Some(outcome),
                _ => None,
            })
            .unwrap();
        assert!(matches!(
            (effect, first_outcome),
            (Effect::SideEffect, Settlement::Unknown { .. })
                | (Effect::ReadOnly, Settlement::Failed { .. })
        ));
        assert!(log.iter().any(|entry| match &entry.body {
            EntryBody::ToolCallSettled {
                call,
                result:
                    StoredOutcome {
                        outcome: Settlement::Failed { failure },
                        ..
                    },
                ..
            } => *call == second.id && failure.code == code::NOT_DISPATCHED,
            _ => false,
        }));
        assert!(!dir.path().join("workspace/must-not-exist").exists());
        kernel.shutdown().await.unwrap();
    }
}

/// The tool it stands in front of, whose calls start and never do anything.
struct Held {
    tool: Arc<dyn Tool>,
    entered: Arc<Notify>,
}

#[async_trait]
impl Tool for Held {
    fn code(&self) -> NativeCode {
        self.tool.code()
    }

    fn spec(&self) -> ToolSpec {
        self.tool.spec()
    }

    fn uses_machine(&self) -> bool {
        self.tool.uses_machine()
    }

    async fn call(&self, _: CallContext, _: serde_json::Map<String, serde_json::Value>) -> Outcome {
        self.entered.notify_one();
        std::future::pending().await
    }
}

/// Have the process stop in the middle of a call of the development tool `name`, after the call did
/// what `did` does in its name, and start again; what the call is then settled as.
async fn interrupted(
    root: &std::path::Path,
    name: &'static str,
    arguments: &str,
    did: impl AsyncFnOnce(&Development, &Registry, &FullNodeStore, Initiator),
) -> (Settlement, String) {
    let proposed = call(name, arguments);
    let provider = ScriptedProvider::new(vec![calls(vec![proposed.clone()])]);
    let entered = Arc::new(Notify::new());
    let worker = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let (path, held) = (root.to_owned(), entered.clone());
    let (old, session) = worker
        .spawn(async move {
            let hold = |deps: &mut KernelDeps| {
                let tool = deps.tools.iter_mut().find(|tool| tool.spec().name == name);
                let tool = tool.unwrap();
                *tool = Arc::new(Held {
                    tool: tool.clone(),
                    entered: held,
                });
            };
            let (kernel, _) =
                kernel_configured(&path, provider, configuration(), vec![], hold).await;
            let session = kernel.open_session("main").await.unwrap();
            kernel
                .submit(session.id, EventId::new(), "go".into(), Vec::new())
                .await
                .unwrap();
            (kernel, session)
        })
        .await
        .unwrap();
    observed(&entered).await;
    crash(worker).await;
    drop(old);
    let initiator = Initiator::Agent {
        session: SessionRef {
            id: session.id,
            name: session.name.clone(),
        },
        call: proposed.id,
        reason: "change it".parse().unwrap(),
    };
    let (development, registry, store) = home(root).await;
    did(&development, &registry, &store, initiator).await;
    close(store).await;
    drop((development, registry));
    let (development, registry, store) = home(root).await;
    let deps = kernel_deps(root, store.clone(), registry, None, Some(development)).await;
    let kernel = Kernel::start(deps).await.unwrap();
    let log = recovered(&kernel, session.id).await;
    let settled = log.into_iter().find_map(|entry| match entry.body {
        EntryBody::ToolCallSettled {
            call,
            result: StoredOutcome {
                outcome, content, ..
            },
            ..
        } if call == proposed.id => Some((outcome, content)),
        _ => None,
    });
    shut_down(kernel, store).await;
    settled.unwrap()
}

/// The home at `root`, whose plugin source `one` loads.
async fn home(root: &std::path::Path) -> (Arc<Development>, Arc<Registry>, Arc<FullNodeStore>) {
    let provider = ScriptedProvider::new(vec![]);
    let runtime = factory_runtime(fixture(provider.clone(), provider.clone()));
    runtime.insert(b"one", fixture(provider.clone(), provider));
    runtime.insert(COMPOSER_BYTES, composer_loaded(Arc::new(TestComposer)));
    scripted_home(root, runtime, configuration(), vec![]).await
}

/// Have the control plane refuse the registration of the call `initiator` names: its number does
/// not follow the latest.
async fn refuse(store: &FullNodeStore, initiator: Initiator) {
    let command = CommandId::tool_call(initiator.call().unwrap());
    let skipped = RegistrationId(next_registration(store).await.0 + 1);
    let node = store.member().node;
    let registration =
        configuration_registration(store, node, skipped, initiator, configuration()).await;
    store.register(command, &registration).await.unwrap();
}

/// An interrupted apply says of each scope what is known: a registration that stands, one that was
/// refused, or that no decision is known.
#[tokio::test]
async fn an_interrupted_apply_settles_as_what_it_registered() {
    const OWN: &str = "node/README.md";
    const SHARED: &str = "AGENTS.md";
    // The paths the call registered, and whether the control plane refused what it offered.
    let scenes: [(&[&str], bool); 4] = [
        (&[OWN, SHARED], false),
        (&[OWN], true),
        (&[OWN], false),
        (&[], false),
    ];
    for (registered, refused) in scenes {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let arguments = r#"{"reason":"change it"}"#;
        let did = async |development: &Development,
                         registry: &Registry,
                         store: &FullNodeStore,
                         by: Initiator| {
            std::fs::create_dir_all(root.join("node")).unwrap();
            for path in registered {
                std::fs::write(root.join(path), "Text").unwrap();
            }
            let never = CancellationToken::new();
            let applied = development.apply(registry, by.clone(), &never);
            applied.await.unwrap();
            if refused {
                refuse(store, by).await;
            }
        };
        let (outcome, content) = interrupted(root, "self_apply", arguments, did).await;
        assert!(
            matches!(
                (registered.contains(&SHARED), refused, outcome),
                (true, false, Settlement::Ok)
                    | (false, true, Settlement::Failed { .. })
                    | (false, false, Settlement::Unknown { .. })
            ),
            "{content}"
        );
        let says = |registration: &str| content.contains(registration);
        assert_eq!(says("test-node:1"), registered.contains(&OWN), "{content}");
        assert_eq!(
            says("registration 2"),
            registered.contains(&SHARED),
            "{content}"
        );
    }
}

/// An interrupted rename settles as the control plane decided it, and the directory is at the name
/// that is registered: it had not moved yet when the process stopped.
#[tokio::test]
async fn an_interrupted_rename_settles_as_it_was_decided() {
    let arguments = r#"{"name":"extra","to":"other","reason":"change it"}"#;
    // Whether the control plane accepted the new name; none when it decided nothing.
    for accepted in [Some(true), Some(false), None] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let (development, registry, store) = home(root).await;
        source_fixture(root, &store, &development, &registry, "extra", b"one").await;
        let plugin = registry.registered_intent(None).await.unwrap().plugins["extra"].id;
        close(store).await;
        drop((development, registry));
        let did = async |_: &Development, _: &Registry, store: &FullNodeStore, by: Initiator| {
            match accepted {
                Some(true) => {
                    let name = "other".parse().unwrap();
                    let change = PluginChange::Renamed { name };
                    let command = CommandId::tool_call(by.call().unwrap());
                    let mut rename = plugin_registration(store, [(plugin, change)]).await;
                    rename.initiator = by;
                    store.register(command, &rename).await.unwrap();
                }
                Some(false) => refuse(store, by).await,
                None => {}
            }
        };
        let (outcome, content) = interrupted(root, "plugin_rename", arguments, did).await;
        let name = match outcome {
            Settlement::Ok if accepted == Some(true) => "other",
            Settlement::Failed { .. } if accepted == Some(false) => "extra",
            Settlement::Unknown { .. } if accepted.is_none() => "extra",
            _ => panic!("accepted {accepted:?}, settled as {content}"),
        };
        let mut plugins = std::fs::read_dir(root.join("plugins")).unwrap();
        assert_eq!(plugins.next().unwrap().unwrap().file_name(), name);
        assert!(plugins.next().is_none());
    }
}

/// A call whose arguments its tool refuses did nothing, so it is settled as refused although no
/// record tells of it.
#[tokio::test]
async fn an_interrupted_call_with_arguments_its_tool_refuses_settles_failed() {
    let dir = tempfile::tempdir().unwrap();
    let did = async |_: &Development, _: &Registry, _: &FullNodeStore, _: Initiator| {};
    let placeholder = r#"{"reason":"<why>"}"#;
    let (outcome, content) = interrupted(dir.path(), "self_apply", placeholder, did).await;
    assert!(
        matches!(&outcome, Settlement::Failed { failure } if failure.code == code::TOOL_INVALID_ARGUMENTS),
        "{content}"
    );
}

/// A scheduling call changes schedules only with its settlement, so one interrupted before it
/// settles leaves none.
#[tokio::test]
async fn an_interrupted_scheduling_call_settles_failed_and_leaves_no_schedule() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().to_owned();
    let tool = Arc::new(GatedTool {
        effect: Effect::ReadOnly,
        entered: Notify::new(),
        dropped: Notify::new(),
        finished: AtomicBool::new(false),
    });
    let remote = tool.clone();
    // Both calls are read-only, so they start in one batch, and neither settles before the
    // gated one finishes.
    let schedule = schedule_creation();
    let gated = call("gated", "{}");
    let provider = ScriptedProvider::new(vec![calls(vec![schedule.clone(), gated])]);
    let worker = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let (old, _, session) = worker
        .spawn(async move {
            let (kernel, store) =
                kernel_configured(&path, provider, configuration(), vec![remote], |_| {}).await;
            let session = kernel.open_session("main").await.unwrap();
            kernel
                .submit(session.id, EventId::new(), "remind me".into(), Vec::new())
                .await
                .unwrap();
            (kernel, store, session)
        })
        .await
        .unwrap();
    observed(&tool.entered).await;
    crash(worker).await;
    observed(&tool.dropped).await;
    drop(old);
    let (kernel, store) = kernel(dir.path(), ScriptedProvider::new(vec![])).await;
    let log = recovered(&kernel, session.id).await;
    assert!(log.iter().any(|entry| matches!(
        &entry.body,
        EntryBody::ToolCallStarted { call, .. } if *call == schedule.id
    )));
    assert!(log.iter().any(|entry| matches!(
        &entry.body,
        EntryBody::ToolCallSettled { call, result: StoredOutcome { outcome: Settlement::Failed { .. }, .. }, action: None } if *call == schedule.id
    )));
    assert!(store.schedules(Some(session.id)).await.unwrap().is_empty());
    assert!(kernel.schedules(None).await.unwrap().is_empty());
    kernel.shutdown().await.unwrap();
}

#[tokio::test]
async fn cancellation_reaches_context_and_shutdown_waits_for_tool_settlement() {
    let dir = tempfile::tempdir().unwrap();
    let source = Arc::new(GatedContext {
        entered: Notify::new(),
        finished: AtomicBool::new(false),
    });
    let provider = ScriptedProvider::new(vec![]);
    let (kernel, _) = kernel_with(dir.path(), provider.clone(), Tz::UTC, |deps| {
        deps.memories = source.clone()
    })
    .await;
    let session = kernel.open_session("main").await.unwrap();
    let mut rx = kernel.subscribe(session.id).await.unwrap();
    kernel
        .submit(session.id, EventId::new(), "hello".into(), Vec::new())
        .await
        .unwrap();
    observed(&source.entered).await;
    assert_eq!(
        kernel.cancel(session.id).await.unwrap(),
        Cancellation::Requested
    );
    let log = finish(&mut rx).await;
    assert!(source.finished.load(Ordering::SeqCst));
    assert!(provider.requests.lock().unwrap().is_empty());
    assert!(matches!(
        log.last().unwrap().body,
        EntryBody::RunEnded {
            end: RunEnd::Cancelled,
            ..
        }
    ));
    kernel.shutdown().await.unwrap();
    drop(kernel);
    let dir = tempfile::tempdir().unwrap();
    let tool = Arc::new(GatedTool {
        effect: Effect::SideEffect,
        entered: Notify::new(),
        dropped: Notify::new(),
        finished: AtomicBool::new(false),
    });
    let (kernel, _) = kernel_configured(
        dir.path(),
        ScriptedProvider::new(vec![calls(vec![call("gated", "{}")])]),
        configuration(),
        vec![tool.clone()],
        |_| {},
    )
    .await;
    let session = kernel.open_session("main").await.unwrap();
    kernel
        .submit(session.id, EventId::new(), "work".into(), Vec::new())
        .await
        .unwrap();
    observed(&tool.entered).await;
    kernel.shutdown().await.unwrap();
    assert!(tool.finished.load(Ordering::SeqCst));
    let log = kernel.log(session.id, None).await.unwrap();
    assert!(matches!(
        log.last().unwrap().body,
        EntryBody::RunEnded {
            end: RunEnd::Cancelled,
            ..
        }
    ));
    assert!(log.iter().any(|e| {
        matches!(
            e.body,
            EntryBody::ToolCallSettled {
                result: StoredOutcome {
                    outcome: Settlement::Ok,
                    ..
                },
                ..
            }
        )
    }));
}

struct BrokenMemories;

#[async_trait]
impl ContextSource for BrokenMemories {
    async fn contribute(&self, _: &ContextQuery) -> Result<OfferedMemories, ContextError> {
        Err(ContextError("memories are unreadable".into()))
    }
}

fn break_memories(deps: &mut KernelDeps) {
    deps.memories = Arc::new(BrokenMemories);
}

#[tokio::test]
async fn safe_mode_bypasses_broken_context_and_offers_only_lifeline_tools() {
    let dir = tempfile::tempdir().unwrap();
    let at = (Utc::now() + chrono::Duration::hours(1)).to_rfc3339();
    let provider = ScriptedProvider::new(vec![
        calls(vec![call(
            "schedule_create",
            &serde_json::json!({ "at": at, "message": "must not be created" }).to_string(),
        )]),
        calls(vec![call(
            "self_apply",
            r#"{"reason":"Apply test intent"}"#,
        )]),
        reply("safe"),
    ]);
    let (kernel, store) = kernel_with(dir.path(), provider.clone(), Tz::UTC, break_memories).await;
    let baseline = kernel
        .registry()
        .registered_intent(None)
        .await
        .unwrap()
        .registration()
        .unwrap();
    provider.steps.lock().unwrap().insert(
        2,
        calls(vec![call(
            "self_rewind",
            &serde_json::json!({"registration": baseline}).to_string(),
        )])
        .map_err(CompleteError::from),
    );
    let session = kernel.open_session("main").await.unwrap();
    let mut rx = kernel.subscribe(session.id).await.unwrap();
    let mut document = configuration();
    document["run"] = serde_json::json!({"max_rounds": 30});
    std::fs::write(
        dir.path().join("config.toml"),
        toml::to_string(&document).unwrap(),
    )
    .unwrap();
    kernel
        .submit(session.id, EventId::new(), "hello".into(), Vec::new())
        .await
        .unwrap();
    let log = finish(&mut rx).await;
    assert!(matches!(
        log.last().unwrap().body,
        EntryBody::RunEnded {
            end: RunEnd::Completed,
            ..
        }
    ));
    assert!(log.iter().any(|e| {
        matches!(
            e.body,
            EntryBody::RoundStarted {
                safe_mode: true,
                ..
            }
        )
    }));
    assert!(kernel.schedules(None).await.unwrap().is_empty());
    assert_eq!(
        log.iter()
            .filter(|entry| matches!(entry.body, EntryBody::ToolCallStarted { .. }))
            .count(),
        2
    );
    let settled = log.iter().filter_map(|entry| match &entry.body {
        EntryBody::ToolCallSettled { result, .. } => Some(&result.outcome),
        _ => None,
    });
    let settled: Vec<_> = settled.collect();
    let succeeded = settled.iter().filter(|it| matches!(it, Settlement::Ok));
    assert_eq!(succeeded.count(), 2);
    assert_eq!(kernel.registry().history(None, 3).await.unwrap().len(), 2);
    assert_eq!(
        kernel
            .registry()
            .view()
            .config
            .kernel
            .max_rounds_per_run
            .get(),
        30
    );
    let unavailable = |outcome: &&Settlement| matches!(outcome, Settlement::Failed { failure } if failure.code == code::TOOL_UNAVAILABLE);
    assert!(settled.iter().any(unavailable));
    assert_lifeline_plan(&store, &log).await;
    kernel.shutdown().await.unwrap();
}

async fn assert_lifeline_plan(store: &enco_host::FullNodeStore, log: &[Entry]) {
    let hash = log
        .iter()
        .find_map(|e| match e.body {
            EntryBody::AttemptStarted { plan, .. } => Some(plan),
            _ => None,
        })
        .unwrap();
    let plan = store.plan(&hash).await.unwrap();
    let mut tools: Vec<_> = plan.tools.iter().map(|tool| tool.name.as_str()).collect();
    tools.sort_unstable();
    let mut expected = enco_host::LIFELINE.to_vec();
    expected.sort_unstable();
    assert_eq!(tools, expected);
}

struct ObservedContext(std::sync::Mutex<Vec<Option<RegisteredText>>>);

#[async_trait]
impl Composer for ObservedContext {
    async fn compose(
        &self,
        _: &ComposerOptions,
        input: &ComposeInput,
    ) -> Result<Composition, Failure> {
        let owner = input.owner_context.as_ref().unwrap();
        self.0.lock().unwrap().push(owner.instructions.clone());
        Ok(Composition::Plan(reply_plan(input)))
    }
}

#[tokio::test]
async fn safe_mode_reads_no_instructions_and_normal_mode_reads_the_registered_ones() {
    let dir = tempfile::tempdir().unwrap();
    let provider = ScriptedProvider::new(vec![reply("safe"), reply("normal")]);
    let contexts = Arc::new(ObservedContext(std::sync::Mutex::new(vec![])));
    let (kernel, _) = kernel_configured_composer(
        dir.path(),
        provider.clone(),
        configuration(),
        vec![],
        contexts.clone(),
        |_| {},
    )
    .await;
    register_instructions(
        kernel.registry(),
        &[("AGENTS.md", Some("Call the owner River."))],
    )
    .await;
    let session = kernel.open_session("main").await.unwrap();
    let mut rx = kernel.subscribe(session.id).await.unwrap();
    kernel.set_safe_mode(true).await.unwrap();
    kernel
        .submit(session.id, EventId::new(), "repair".into(), Vec::new())
        .await
        .unwrap();
    finish(&mut rx).await;
    kernel.set_safe_mode(false).await.unwrap();
    kernel
        .submit(session.id, EventId::new(), "hello again".into(), Vec::new())
        .await
        .unwrap();
    finish(&mut rx).await;
    assert_eq!(
        *contexts.0.lock().unwrap(),
        [None, Some(registered_text("Call the owner River."))]
    );
    kernel.shutdown().await.unwrap();
}

struct Dropped<'a>(&'a Notify);

impl Drop for Dropped<'_> {
    fn drop(&mut self) {
        self.0.notify_one();
    }
}

async fn observed(notify: &Notify) {
    tokio::time::timeout(std::time::Duration::from_secs(15), notify.notified())
        .await
        .expect("test operation did not reach its observation point");
}
