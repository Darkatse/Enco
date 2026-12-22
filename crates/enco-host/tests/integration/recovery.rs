#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "helpers outside #[test] functions fail the test by panicking"
)]
use crate::support;

use async_trait::async_trait;
use enco_core::*;
use enco_kernel::*;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use support::*;
use tokio::sync::Notify;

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
                    outcome,
                    outgoing: None,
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
                outcome: Settlement::Failed { failure },
                ..
            } => *call == second.id && failure.code == code::NOT_DISPATCHED,
            _ => false,
        }));
        assert!(!dir.path().join("workspace/must-not-exist").exists());
        kernel.shutdown().await.unwrap();
    }
}

/// A call that offers a registration hands the control plane a command derived from the call,
/// so the decision is found where the Log has no result.
#[tokio::test]
async fn an_interrupted_call_settles_as_the_control_plane_decided_its_registration() {
    for accepted in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_owned();
        let tool = Arc::new(GatedTool {
            effect: Effect::SideEffect,
            entered: Notify::new(),
            dropped: Notify::new(),
            finished: AtomicBool::new(false),
        });
        let remote = tool.clone();
        let offering = call("gated", "{}");
        let provider = ScriptedProvider::new(vec![calls(vec![offering.clone()])]);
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
                    .submit(session.id, EventId::new(), "register".into(), Vec::new())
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
        // The control plane decided the registration before the process stopped: it accepted
        // the one that follows the latest, and rejected one that does not.
        let store = open_store(dir.path()).await;
        let next = next_registration(&store).await;
        let number = if accepted {
            next
        } else {
            RegistrationId(next.0 + 1)
        };
        let initiator = Initiator::Agent {
            session: SessionRef {
                id: session.id,
                name: session.name.clone(),
            },
            call: offering.id,
            reason: "change the configuration".parse().unwrap(),
        };
        let registration = configuration_registration(
            &store,
            store.member().node,
            number,
            initiator,
            configuration(),
        )
        .await;
        store
            .register(CommandId::tool_call(offering.id), &registration)
            .await
            .unwrap();
        close(store).await;
        let (kernel, _) = kernel(dir.path(), ScriptedProvider::new(vec![])).await;
        let log = recovered(&kernel, session.id).await;
        let outcome = log
            .iter()
            .find_map(|entry| match &entry.body {
                EntryBody::ToolCallSettled { call, outcome, .. } if *call == offering.id => {
                    Some(outcome)
                }
                _ => None,
            })
            .unwrap();
        assert!(matches!(
            (accepted, outcome),
            (true, Settlement::Ok) | (false, Settlement::Failed { .. })
        ));
        kernel.shutdown().await.unwrap();
    }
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
        EntryBody::ToolCallSettled {
            call,
            outcome: Settlement::Failed { .. },
            schedule: None,
            ..
        } if *call == schedule.id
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
    assert!(kernel.cancel(session.id).unwrap());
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
                outcome: Settlement::Ok,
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
    assert_eq!(
        log.iter()
            .filter(|entry| matches!(
                entry.body,
                EntryBody::ToolCallSettled {
                    outcome: Settlement::Ok,
                    ..
                }
            ))
            .count(),
        2
    );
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
    assert!(log.iter().any(|entry| match &entry.body {
        EntryBody::ToolCallSettled {
            outcome: Settlement::Failed { failure },
            ..
        } => failure.code == code::TOOL_UNAVAILABLE,
        _ => false,
    }));
    assert_lifeline_plan(&store, &log).await;
    kernel.shutdown().await.unwrap();
}

async fn assert_lifeline_plan(store: &enco_host::SqliteStore, log: &[Entry]) {
    let hash = log
        .iter()
        .find_map(|e| match e.body {
            EntryBody::AttemptStarted { plan, .. } => Some(plan),
            _ => None,
        })
        .unwrap();
    let plan = store.plan(&hash).await.unwrap();
    let mut tools: Vec<_> = plan
        .tools
        .iter()
        .map(|(_, tool)| tool.name.as_str())
        .collect();
    tools.sort_unstable();
    let mut expected = enco_host::LIFELINE.to_vec();
    expected.sort_unstable();
    assert_eq!(tools, expected);
}

struct ObservedContext(std::sync::Mutex<Vec<Option<String>>>);

#[async_trait]
impl Composer for ObservedContext {
    async fn compose(
        &self,
        _: &ComposerOptions,
        input: &ComposeInput,
    ) -> Result<Composition, Failure> {
        self.0
            .lock()
            .unwrap()
            .push(input.owner_instructions.clone());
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
        [None, Some("Call the owner River.".into())]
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
