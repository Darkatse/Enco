use crate::support;

use enco_core::*;
use enco_kernel::{Cancellation, Kernel, Store};
use std::sync::Arc;
use support::*;

#[tokio::test]
async fn recorded_requests_match_provider_input_and_tool_history_survives_restart() {
    let dir = tempfile::tempdir().unwrap();
    let write = call("fs_write", r#"{"path":"note.txt","content":"hello"}"#);
    let provider = ScriptedProvider::new(vec![calls(vec![write.clone()]), reply("done")]);
    let (kernel, store) = kernel(dir.path(), provider.clone()).await;
    let session = kernel.open_session("main").await.unwrap();
    let mut rx = kernel.subscribe(session.id).await.unwrap();
    kernel
        .submit(
            session.id,
            EventId::new(),
            "write a note".into(),
            Vec::new(),
        )
        .await
        .unwrap();
    let entries = finish(&mut rx).await;
    let requests = provider.requests.lock().unwrap().clone();
    let starts: Vec<_> = entries
        .iter()
        .filter_map(|e| match e.body {
            EntryBody::AttemptStarted { attempt, plan, .. } => Some((attempt, plan)),
            _ => None,
        })
        .collect();
    assert_eq!(starts.len(), requests.len());
    for ((attempt, _), request) in starts.iter().zip(&requests) {
        assert_eq!(
            serde_json::to_value(
                kernel
                    .inspect(session.id, Some(*attempt))
                    .await
                    .unwrap()
                    .request
            )
            .unwrap(),
            serde_json::to_value(request).unwrap()
        );
    }
    // The next process must continue from the Log even if the last plan was removed.
    let (_, hash) = starts.last().unwrap();
    let connection = rusqlite::Connection::open(dir.path().join("enco.db")).unwrap();
    connection
        .pragma_update(None, "foreign_keys", false)
        .unwrap();
    connection
        .execute("DELETE FROM context_plans WHERE hash=?", [hash.to_string()])
        .unwrap();
    drop(rx);
    shut_down(kernel, store).await;

    let provider = ScriptedProvider::new(vec![reply("continued")]);
    let (kernel, _) = support::kernel(dir.path(), provider.clone()).await;
    assert_eq!(kernel.log(session.id, None).await.unwrap(), entries);
    let mut rx = kernel.subscribe(session.id).await.unwrap();
    kernel
        .submit(session.id, EventId::new(), "continue".into(), Vec::new())
        .await
        .unwrap();
    finish(&mut rx).await;
    let restored = provider.requests.lock().unwrap()[0].messages.clone();
    let tool_result = requests[1]
        .messages
        .iter()
        .find(|m| m.role == Role::Tool)
        .unwrap();
    assert!(restored.contains(tool_result));

    let inspection = kernel.inspect(session.id, None).await.unwrap();
    assert!(
        inspection
            .plan
            .omitted
            .iter()
            .any(|o| o.source == format!("previous-plan:{hash}"))
    );
    kernel.shutdown().await.unwrap();
}

/// A root gets its row as the node applies the control plane, also once the request that created it
/// has given up waiting. No call has started an actor for it then, and an input still reaches it.
#[tokio::test]
async fn an_input_starts_the_actor_of_a_session_that_has_none() {
    let dir = tempfile::tempdir().unwrap();
    let scripted = ScriptedProvider::new(vec![reply("answered")]);
    let provider = Arc::new(PausedProvider::new(scripted, None, true));
    let (kernel, store) = kernel(dir.path(), provider.clone()).await;
    let root = root_named(&store, "late").await;
    assert_eq!(kernel.cancel(root.id).await.unwrap(), Cancellation::NoRun);
    kernel
        .submit(root.id, EventId::new(), "hello".into(), Vec::new())
        .await
        .unwrap();
    provider.entered.notified().await;
    let mut entries = kernel.subscribe(root.id).await.unwrap();
    provider.resume.notify_one();
    let ended = finish(&mut entries).await;
    assert!(matches!(
        ended.last().unwrap().body,
        EntryBody::RunEnded {
            end: RunEnd::Completed,
            ..
        }
    ));
    kernel.shutdown().await.unwrap();
}

/// The first Round changes the limit, and the Run it is in goes by the new one.
#[tokio::test]
async fn a_changed_round_limit_applies_to_the_run_going_on() {
    let read = || calls(vec![call("fs_read", r#"{"path":"notes.txt"}"#)]);
    for (limit, second, ended) in [
        (1, reply("done"), RunEnd::Completed),
        (3, read(), RunEnd::BudgetExhausted),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let apply = call("self_apply", r#"{"reason":"Change the limit"}"#);
        let provider = ScriptedProvider::new(vec![calls(vec![apply]), second, reply("too many")]);
        let mut document = configuration();
        document["run"] = serde_json::json!({"max_rounds": limit});
        let (kernel, _) = kernel_configured(
            dir.path(),
            provider.clone(),
            document.clone(),
            vec![],
            |_| {},
        )
        .await;
        document["run"] = serde_json::json!({"max_rounds": 2});
        let changed = toml::to_string(&document).unwrap();
        std::fs::write(dir.path().join("config.toml"), changed).unwrap();
        let session = kernel.open_session("main").await.unwrap();
        let mut entries = kernel.subscribe(session.id).await.unwrap();
        kernel
            .submit(session.id, EventId::new(), "hello".into(), Vec::new())
            .await
            .unwrap();
        let log = finish(&mut entries).await;
        let EntryBody::RunEnded { end, .. } = &log.last().unwrap().body else {
            panic!("the Run did not end");
        };
        assert_eq!(*end, ended);
        assert_eq!(provider.requests.lock().unwrap().len(), 2);
        kernel.shutdown().await.unwrap();
    }
}

/// A root can be archived before anything started an actor for it. Whoever subscribes then still
/// sees it take its halt: the subscription ends after that, not before.
#[tokio::test]
async fn a_subscription_to_an_archived_session_ends_once_it_has_taken_its_halt() {
    let dir = tempfile::tempdir().unwrap();
    let (kernel, store) = kernel(dir.path(), ScriptedProvider::new(vec![])).await;
    let root = root_named(&store, "late").await;
    let archived = store.archive(root.id, None, chrono::Utc::now());
    archived.await.unwrap().unwrap();
    let mut entries = kernel.subscribe(root.id).await.unwrap();
    while entries.next().await.unwrap().is_some() {}
    assert!(store.pending(root.id).await.unwrap().is_empty());
    kernel.shutdown().await.unwrap();
}

/// A subscriber reads the Log at its own position, so it gets every entry however far it falls
/// behind.
#[tokio::test]
async fn a_subscriber_that_falls_behind_still_gets_every_entry() {
    let dir = tempfile::tempdir().unwrap();
    let (kernel, store) = kernel(dir.path(), ScriptedProvider::new(vec![])).await;
    let main = root_named(&store, "main").await;
    let mut entries = kernel.subscribe(main.id).await.unwrap();
    let run = RunId::new();
    for seq in 1..=3 {
        let entry = Entry {
            pos: LogPos {
                epoch: Epoch(1),
                seq: Seq(seq),
            },
            at: Utc::now(),
            body: EntryBody::RunStarted { run },
        };
        let commit = enco_kernel::Commit {
            entries: vec![entry],
            plan: None,
            deliveries: Vec::new(),
        };
        store.commit(main.id, Arc::new(commit)).await.unwrap();
    }
    for seq in 1..=3 {
        let entry = entries.next().await.unwrap().unwrap();
        assert_eq!(entry.pos.seq, Seq(seq));
    }
    kernel.shutdown().await.unwrap();
}

/// The host stopped after a halt was written and before the Session took it, and an input followed.
#[tokio::test]
async fn a_halt_left_from_before_a_restart_does_not_stop_the_run_that_answers_the_next_input() {
    let dir = tempfile::tempdir().unwrap();
    let (first, store) = kernel(dir.path(), ScriptedProvider::new(vec![])).await;
    shut_down(first, store).await;
    let store = serve(dir.path()).await.unwrap();
    // The kernel also starts these to take their halts, while the Session takes its own and goes on.
    for name in ["one", "two", "three", "four", "five", "six"] {
        let root = root_named(&store, name).await;
        let archived = store.archive(root.id, None, chrono::Utc::now());
        archived.await.unwrap().unwrap();
    }
    let main = root_named(&store, "main").await;
    let session = main.id;
    let input = Event {
        id: EventId::new(),
        session,
        source: EventSource::Cli,
        body: EventBody::UserMessage {
            text: "hello".into(),
            attachments: vec![],
            unviewable: vec![],
            earlier: vec![],
            quote: None,
        },
        received_at: chrono::Utc::now(),
    };
    let left = [halt_of(main.reference()), input];
    store.accept(&left, None).await.unwrap();
    close(store).await;

    let provider = ScriptedProvider::new(vec![reply("hello back")]);
    let (kernel, _) = kernel(dir.path(), provider).await;
    let mut rx = kernel.subscribe(session).await.unwrap();
    let ended = |entries: &[Entry]| {
        entries.iter().find_map(|entry| match &entry.body {
            EntryBody::RunEnded { end, .. } => Some(end.clone()),
            _ => None,
        })
    };
    let end = match ended(&kernel.log(session, None).await.unwrap()) {
        Some(end) => Some(end),
        None => ended(&finish(&mut rx).await),
    };
    assert_eq!(end, Some(RunEnd::Completed));
    kernel.shutdown().await.unwrap();
}

#[tokio::test]
async fn file_pages_preserve_complete_lines_and_oversized_lines_use_the_shared_fallback() {
    let dir = tempfile::tempdir().unwrap();
    let provider = ScriptedProvider::new(vec![]);
    let (kernel, store) = kernel(dir.path(), provider.clone()).await;
    let expected: Vec<_> = (0..80)
        .map(|i| format!("{i}: {}", "中文".repeat(100)))
        .collect();
    std::fs::write(dir.path().join("workspace/pages.txt"), expected.join("\n")).unwrap();
    let session = kernel.open_session("main").await.unwrap();
    let mut rx = kernel.subscribe(session.id).await.unwrap();
    let mut offset = 1;
    let mut read_lines = vec![];
    loop {
        provider.script([
            calls(vec![call(
                "fs_read",
                &serde_json::json!({"path": "pages.txt", "offset": offset}).to_string(),
            )]),
            reply("page read"),
        ]);
        kernel
            .submit(session.id, EventId::new(), "next page".into(), Vec::new())
            .await
            .unwrap();
        let entries = finish(&mut rx).await;
        let (content, full) = entries
            .iter()
            .find_map(|entry| match &entry.body {
                EntryBody::ToolCallSettled {
                    result:
                        StoredOutcome {
                            outcome: Settlement::Ok,
                            content,
                            full,
                            ..
                        },
                    ..
                } => Some((content, full)),
                _ => None,
            })
            .unwrap();
        assert!(full.is_none());
        assert!(content.len() <= 16 * 1024);
        let (header, body) = content.split_once('\n').unwrap();
        read_lines.extend(body.lines().map(str::to_owned));
        let Some((_, next)) = header.split_once("continue at offset ") else {
            break;
        };
        let next: usize = next.trim_end_matches(']').parse().unwrap();
        assert!(next > offset);
        assert_eq!(next, read_lines.len() + 1);
        offset = next;
    }
    assert!(offset > 1, "the file must require multiple pages");
    assert_eq!(read_lines, expected);

    let long_line = "界".repeat(10_000);
    std::fs::write(
        dir.path().join("workspace/long.txt"),
        format!("{long_line}\ntail"),
    )
    .unwrap();
    provider.script([
        calls(vec![call("fs_read", r#"{"path":"long.txt"}"#)]),
        reply("long line read"),
    ]);
    kernel
        .submit(
            session.id,
            EventId::new(),
            "read the long line".into(),
            Vec::new(),
        )
        .await
        .unwrap();
    let entries = finish(&mut rx).await;
    let (content, hash) = entries
        .iter()
        .find_map(|entry| match &entry.body {
            EntryBody::ToolCallSettled {
                result:
                    StoredOutcome {
                        outcome: Settlement::Ok,
                        content,
                        full: Some(hash),
                        ..
                    },
                ..
            } => Some((content, hash)),
            _ => None,
        })
        .unwrap();
    let header = "[lines 1-1 of 2; continue at offset 2]\n";
    assert!(content.starts_with(header));
    assert!(content.len() <= 16 * 1024);
    assert_eq!(
        store.get_blob(hash).await.unwrap(),
        format!("{header}{long_line}").as_bytes()
    );
    kernel.shutdown().await.unwrap();
}

/// What a command came to is said at the beginning of its result and what went wrong often at the
/// end, so a result too long to show whole shows both, and the whole is kept as it was given.
#[tokio::test]
async fn an_overlong_result_shows_its_beginning_and_its_end_and_is_kept_whole() {
    let dir = tempfile::tempdir().unwrap();
    let build = r#"{"command": "seq 5000; echo it failed; exit 3"}"#;
    let provider = ScriptedProvider::new(vec![
        calls(vec![call("shell_exec", build)]),
        reply("it failed"),
    ]);
    let (kernel, store) = kernel(dir.path(), provider).await;
    let session = kernel.open_session("main").await.unwrap();
    let mut rx = kernel.subscribe(session.id).await.unwrap();
    kernel
        .submit(session.id, EventId::new(), "build".into(), Vec::new())
        .await
        .unwrap();
    let entries = finish(&mut rx).await;
    let result = entries.iter().find_map(|entry| match &entry.body {
        EntryBody::ToolCallSettled { result, .. } => Some(result),
        _ => None,
    });
    let result = result.unwrap();
    let numbers: String = (1..=5000).map(|number| format!("{number}\n")).collect();
    let whole = format!("Exit code 3.\n\n{numbers}it failed\n");
    let (first, rest) = result.content.split_once("\n[truncated: ").unwrap();
    let (_, last) = rest.split_once("]\n").unwrap();
    assert_eq!(first, &whole[..4096]);
    assert_eq!(last, &whole[whole.len() - 4096..]);
    let kept = store.get_blob(&result.full.unwrap()).await.unwrap();
    assert_eq!(kept, whole.as_bytes());
    kernel.shutdown().await.unwrap();
}

#[tokio::test]
async fn unavailable_calls_and_invalid_arguments_are_settled_without_dispatch() {
    let dir = tempfile::tempdir().unwrap();
    let provider = ScriptedProvider::new(vec![
        calls(vec![
            call("missing", "{}"),
            call("fs_write", "[]"),
            call(
                "shell_exec",
                r#"{"command":"touch wrong-directory","workdir":"/tmp"}"#,
            ),
        ]),
        reply("understood"),
    ]);
    let (kernel, _) = kernel(dir.path(), provider).await;
    let session = kernel.open_session("main").await.unwrap();
    let mut rx = kernel.subscribe(session.id).await.unwrap();
    kernel
        .submit(
            session.id,
            EventId::new(),
            "test failures".into(),
            Vec::new(),
        )
        .await
        .unwrap();
    let entries = finish(&mut rx).await;
    assert!(
        !entries
            .iter()
            .any(|e| matches!(e.body, EntryBody::ToolCallStarted { .. }))
    );
    assert!(!dir.path().join("workspace/wrong-directory").exists());
    let codes: Vec<_> = entries
        .iter()
        .filter_map(|e| match &e.body {
            EntryBody::ToolCallSettled {
                result:
                    StoredOutcome {
                        outcome: Settlement::Failed { failure },
                        ..
                    },
                ..
            } => Some(failure.code.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(
        codes,
        vec![
            code::TOOL_UNAVAILABLE,
            code::TOOL_INVALID_ARGUMENTS,
            code::TOOL_INVALID_ARGUMENTS
        ]
    );
    assert!(matches!(
        entries.last().unwrap().body,
        EntryBody::RunEnded {
            end: RunEnd::Completed,
            ..
        }
    ));
    kernel.shutdown().await.unwrap();
}

// The retry backoff elapses on the paused clock instead of in real time.
#[tokio::test(start_paused = true)]
async fn retries_reuse_the_frozen_plan_and_nonretryable_failures_end_the_run() {
    let dir = tempfile::tempdir().unwrap();
    let provider = ScriptedProvider::new(vec![
        Err(Failure {
            code: code::PROVIDER_NETWORK.into(),
            message: "offline".into(),
            retryable: true,
        }),
        reply("ok"),
        Err(Failure {
            code: code::PROVIDER_AUTH.into(),
            message: "bad credentials".into(),
            retryable: false,
        }),
    ]);
    let (kernel, _) = kernel(dir.path(), provider.clone()).await;
    let session = kernel.open_session("main").await.unwrap();
    let mut rx = kernel.subscribe(session.id).await.unwrap();
    kernel
        .submit(session.id, EventId::new(), "hello".into(), Vec::new())
        .await
        .unwrap();
    let entries = finish(&mut rx).await;
    let plans: Vec<_> = entries
        .iter()
        .filter_map(|e| match e.body {
            EntryBody::AttemptStarted { plan, .. } => Some(plan),
            _ => None,
        })
        .collect();
    assert_eq!(plans.len(), 2);
    assert_eq!(plans[0], plans[1]);
    {
        let requests = provider.requests.lock().unwrap();
        assert_eq!(requests[0], requests[1]);
    }
    kernel
        .submit(session.id, EventId::new(), "again".into(), Vec::new())
        .await
        .unwrap();
    let entries = finish(&mut rx).await;
    assert!(matches!(
        &entries.last().unwrap().body,
        EntryBody::RunEnded {
            end: RunEnd::Failed { failure },
            ..
        } if failure.code == code::PROVIDER_AUTH
    ));
    kernel.shutdown().await.unwrap();
}

struct ToolOutsideRound;

#[async_trait::async_trait]
impl enco_kernel::Composer for ToolOutsideRound {
    async fn compose(
        &self,
        _: &enco_kernel::ComposerOptions,
        input: &enco_kernel::ComposeInput,
    ) -> Result<enco_kernel::Composition, Failure> {
        let mut plan = reply_plan(input);
        plan.tools.push("absent".into());
        Ok(enco_kernel::Composition::Plan(plan))
    }
}

#[tokio::test]
async fn a_tool_outside_the_round_is_rejected_before_any_provider_request() {
    let dir = tempfile::tempdir().unwrap();
    let provider = ScriptedProvider::new(vec![]);
    let (kernel, _) = kernel_configured_composer(
        dir.path(),
        provider.clone(),
        configuration(),
        vec![],
        Arc::new(ToolOutsideRound),
        |_| {},
    )
    .await;
    let session = kernel.open_session("main").await.unwrap();
    let mut rx = kernel.subscribe(session.id).await.unwrap();
    kernel
        .submit(session.id, EventId::new(), "hello".into(), Vec::new())
        .await
        .unwrap();
    let log = finish(&mut rx).await;
    assert!(provider.requests.lock().unwrap().is_empty());
    assert!(matches!(
        &log.last().unwrap().body,
        EntryBody::RunEnded { end: RunEnd::Failed { failure }, .. } if failure.code == code::PLUGIN_CONTRACT
    ));
    kernel.shutdown().await.unwrap();
}

/// Replies within `reply` output tokens, and summarizes the history within `compaction` once a
/// Round has ended.
struct Limited {
    reply: u32,
    compaction: u32,
}

#[async_trait::async_trait]
impl enco_kernel::Composer for Limited {
    async fn compose(
        &self,
        _: &enco_kernel::ComposerOptions,
        input: &enco_kernel::ComposeInput,
    ) -> Result<enco_kernel::Composition, Failure> {
        if let (Some(_), Some(upto)) = (&input.compaction, input.transcript.round_ends.last()) {
            let mut plan = reply_plan(input);
            plan.tools.clear();
            plan.max_output_tokens = self.compaction;
            return Ok(enco_kernel::Composition::Compact { upto: *upto, plan });
        }
        let mut plan = reply_plan(input);
        plan.max_output_tokens = self.reply;
        Ok(enco_kernel::Composition::Plan(plan))
    }
}

/// The Log of each message's Run, in order, under `composer` with the compaction endpoint's
/// output limited to 256 tokens.
#[expect(clippy::unwrap_used, reason = "fixtures fail the test with context")]
async fn limited(
    composer: Limited,
    messages: &[&str],
    provider: Arc<ScriptedProvider>,
) -> Vec<Vec<Entry>> {
    let dir = tempfile::tempdir().unwrap();
    let mut document = configuration();
    document["endpoint"]["compaction"]["max_output_tokens"] = 256.into();
    let (kernel, _) = kernel_configured_composer(
        dir.path(),
        provider,
        document,
        vec![],
        Arc::new(composer),
        |_| {},
    )
    .await;
    let session = kernel.open_session("main").await.unwrap();
    let mut rx = kernel.subscribe(session.id).await.unwrap();
    let mut logs = vec![];
    for message in messages {
        kernel
            .submit(session.id, EventId::new(), (*message).into(), Vec::new())
            .await
            .unwrap();
        logs.push(finish(&mut rx).await);
    }
    kernel.shutdown().await.unwrap();
    logs
}

#[expect(clippy::unwrap_used, reason = "fixtures fail the test with context")]
fn failed_by_contract(log: &[Entry]) -> bool {
    matches!(
        &log.last().unwrap().body,
        EntryBody::RunEnded { end: RunEnd::Failed { failure }, .. } if failure.code == code::PLUGIN_CONTRACT
    )
}

#[tokio::test]
async fn output_limits_stay_within_the_budget_of_the_target_they_are_for() {
    for reply in [0, 8193] {
        let provider = ScriptedProvider::new(vec![]);
        let logs = limited(
            Limited {
                reply,
                compaction: 256,
            },
            &["hello"],
            provider.clone(),
        )
        .await;
        assert!(failed_by_contract(&logs[0]), "a reply limited to {reply}");
        assert!(provider.requests.lock().unwrap().is_empty());
    }
    // 8192 fits the reply endpoint's budget, but not the compaction endpoint's 256.
    let provider = ScriptedProvider::new(vec![reply("done")]);
    let limits = Limited {
        reply: 8192,
        compaction: 8192,
    };
    let logs = limited(limits, &["hello", "again"], provider.clone()).await;
    assert!(!failed_by_contract(&logs[0]));
    assert!(failed_by_contract(&logs[1]));
    assert_eq!(provider.requests.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn startup_requires_host_tool_declarations_to_match_handlers() {
    for missing in [true, false] {
        let root = tempfile::tempdir().unwrap();
        let store = Arc::new(open_store(root.path()).await);
        let runtime = Arc::new(ScriptedRuntime::default());
        let provider = ScriptedProvider::new(vec![]);
        runtime.insert(FACTORY_BYTES, fixture(provider.clone(), provider));
        let mut declared = registry_deps(store.clone(), runtime, FACTORY_BYTES);
        if missing {
            declared.host_tool_names.retain(|name| name != "fs_read");
        } else {
            declared.host_tool_names.push("absent_handler".into());
        }
        let registry = open_registry(
            declared,
            configuration_request(&store, configuration()).await,
        )
        .await
        .unwrap();
        let error = Kernel::start(kernel_deps(root.path(), store, registry, None, None).await)
            .await
            .err()
            .unwrap();
        assert!(matches!(&error, enco_kernel::KernelError::Config(_)));
        assert!(
            error
                .to_string()
                .contains(if missing { "fs_read" } else { "absent_handler" })
        );
    }
}
