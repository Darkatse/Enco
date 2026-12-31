#![expect(
    clippy::unwrap_used,
    reason = "helpers outside #[test] functions fail the test by panicking"
)]
use crate::support;

use async_trait::async_trait;
use enco_core::*;
use enco_kernel::*;
use std::sync::Arc;
use support::*;

fn configured() -> serde_json::Value {
    let mut document = configuration();
    document["endpoint"]["alternate-reply"] = document["endpoint"]["reply"].clone();
    document["endpoint"]["alternate-compaction"] = document["endpoint"]["compaction"].clone();
    document["endpoint"]["reply"]["model"] = "old-reply".into();
    document["endpoint"]["reply"]["window_tokens"] = 6000.into();
    document["endpoint"]["reply"]["max_output_tokens"] = 256.into();
    document["endpoint"]["compaction"]["model"] = "old-compaction".into();
    document["endpoint"]["compaction"]["max_output_tokens"] = 512.into();
    document["endpoint"]["alternate-reply"]["model"] = "new-reply".into();
    document["endpoint"]["alternate-compaction"]["model"] = "new-compaction".into();
    document["profile"]["alternate"] =
        serde_json::json!({"reply": ["alternate-reply"], "compaction": ["alternate-compaction"]});
    document
}

/// Starts a compaction on `main` and, while it is in flight, either
/// assigns `main` the alternate profile or redefines its default one; returns that Round.
async fn change_profile_during_compaction(
    kernel: &Kernel,
    store: &enco_host::FullNodeStore,
    provider: &PausedProvider,
    main: SessionId,
    update_definition: bool,
) -> RoundId {
    let mut rx = kernel.subscribe(main).await.unwrap();
    let conversation = async {
        for n in 0..2 {
            kernel
                .submit(main, EventId::new(), format!("History {n}"), Vec::new())
                .await
                .unwrap();
            assert!(matches!(
                finish(&mut rx).await.last().unwrap().body,
                EntryBody::RunEnded {
                    end: RunEnd::Completed,
                    ..
                }
            ));
        }
    };
    let switch = async {
        provider.entered.notified().await;
        let log = kernel.log(main, None).await.unwrap();
        let round = log
            .iter()
            .rev()
            .find_map(|entry| match entry.body {
                EntryBody::AttemptStarted { round, .. } => Some(round),
                _ => None,
            })
            .unwrap();
        if update_definition {
            let mut document = configured();
            document["profile"]["default"] = document["profile"]["alternate"].clone();
            submit(
                kernel.registry(),
                configuration_request(store, document).await,
            )
            .await
            .unwrap();
        } else {
            kernel
                .set_profile(main, &"alternate".parse().unwrap())
                .await
                .unwrap();
        }
        let sessions = sessions_here(kernel).await;
        assert_eq!(
            sessions
                .iter()
                .find(|(session, _)| session.id == main)
                .unwrap()
                .0
                .profile
                .as_str(),
            if update_definition {
                "default"
            } else {
                "alternate"
            }
        );
        provider.resume.notify_one();
        round
    };
    let (_, round) = tokio::time::timeout(std::time::Duration::from_secs(15), async {
        tokio::join!(conversation, switch)
    })
    .await
    .unwrap();
    round
}

#[tokio::test]
async fn profile_changes_bind_at_round_boundaries() {
    for update_definition in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let scripted = ScriptedProvider::new((0..30).map(|_| reply("summary or reply")).collect());
        // Two Rounds of calls, so the summary can leave the second to answer.
        for _ in 0..2 {
            scripted.steps.lock().unwrap().push_front(
                calls(vec![call("fs_list", r#"{"path":"."}"#)]).map_err(CompleteError::from),
            );
        }
        let provider = Arc::new(PausedProvider::new(
            scripted.clone(),
            Some("old-compaction"),
            true,
        ));
        let (kernel, store) = kernel_configured_composer(
            dir.path(),
            provider.clone(),
            configured(),
            vec![],
            Arc::new(HistoryComposer),
            |_| {},
        )
        .await;
        let main = kernel.open_session("main").await.unwrap();
        let other = kernel.open_session("other").await.unwrap();
        let round = change_profile_during_compaction(
            &kernel,
            &store,
            &provider,
            main.id,
            update_definition,
        )
        .await;
        let log = kernel.log(main.id, None).await.unwrap();
        let models: Vec<_> = log
            .iter()
            .filter_map(|entry| match &entry.body {
                EntryBody::AttemptStarted {
                    round: id,
                    settings,
                    ..
                } if *id == round => Some(settings.model.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(models, ["old-compaction", "old-reply"]);
        assert_eq!(
            scripted.settings.lock().unwrap().last().unwrap().model,
            "new-reply"
        );
        let mut other_rx = kernel.subscribe(other.id).await.unwrap();
        kernel
            .submit(
                other.id,
                EventId::new(),
                "independent profile".into(),
                Vec::new(),
            )
            .await
            .unwrap();
        finish(&mut other_rx).await;
        assert_eq!(
            kernel.inspect(other.id, None).await.unwrap().settings.model,
            if update_definition {
                "new-reply"
            } else {
                "old-reply"
            }
        );
        assert_eq!(
            kernel.inspect(main.id, None).await.unwrap().settings.model,
            "new-reply"
        );
        kernel.shutdown().await.unwrap();
    }
}

/// Only whoever offers a registration checks that no Session it sees uses a profile the
/// registration removes. A use it did not see keeps no node from following: the next Round of that
/// Session says that the profile is gone, and a change that removes no profile is registered as
/// ever.
#[tokio::test]
async fn a_registration_is_followed_where_a_session_uses_a_profile_it_removed() {
    let dir = tempfile::tempdir().unwrap();
    let scripted = ScriptedProvider::new(vec![]);
    let (kernel, store) =
        kernel_configured(dir.path(), scripted.clone(), configured(), vec![], |_| {}).await;
    let main = kernel.open_session("main").await.unwrap();
    kernel
        .set_profile(main.id, &"alternate".parse().unwrap())
        .await
        .unwrap();
    let mut without = configured();
    without["profile"]
        .as_object_mut()
        .unwrap()
        .remove("alternate");
    let registration = configuration_registration(
        &store,
        store.member().node,
        next_registration(&store).await,
        Initiator::Owner { reason: None },
        without.clone(),
    )
    .await;
    let decision = store.register(CommandId::new(), &registration).await;
    assert!(matches!(
        decision.unwrap(),
        RegistrationDecision::Accepted { .. }
    ));
    shut_down(kernel, store).await;

    let (kernel, store) = support::kernel(dir.path(), scripted.clone()).await;
    let status = kernel.registry().status().await.unwrap();
    assert_eq!(status.followed, registration.id);
    assert!(status.behind.is_none());
    let mut rx = kernel.subscribe(main.id).await.unwrap();
    kernel
        .submit(main.id, EventId::new(), "continue".into(), Vec::new())
        .await
        .unwrap();
    assert!(matches!(
        &finish(&mut rx).await.last().unwrap().body,
        EntryBody::RunEnded { end: RunEnd::Failed { failure }, .. }
            if failure.code == code::PROFILE_UNKNOWN
    ));
    without["run"] = serde_json::json!({"max_rounds": 7});
    submit(
        kernel.registry(),
        configuration_request(&store, without).await,
    )
    .await
    .unwrap();
    shut_down(kernel, store).await;
}

#[tokio::test]
async fn a_session_whose_profile_was_rolled_back_away_remains_recoverable() {
    let dir = tempfile::tempdir().unwrap();
    let scripted = ScriptedProvider::new((0..30).map(|_| reply("summary or reply")).collect());
    let (kernel, store) =
        kernel_configured(dir.path(), scripted.clone(), configured(), vec![], |_| {}).await;
    let mut earlier = configured();
    earlier["profile"]
        .as_object_mut()
        .unwrap()
        .remove("alternate");
    submit(
        kernel.registry(),
        configuration_request(&store, earlier).await,
    )
    .await
    .unwrap();
    submit(
        kernel.registry(),
        configuration_request(&store, configured()).await,
    )
    .await
    .unwrap();
    let main = kernel.open_session("main").await.unwrap();
    let other = kernel.open_session("other").await.unwrap();
    kernel
        .set_profile(main.id, &"alternate".parse().unwrap())
        .await
        .unwrap();
    kernel.registry().rollback().await.unwrap();
    shut_down(kernel, store).await;

    // Mechanical rollback can remove an in-use name; restarting still restores that generation.
    let (kernel, _) = support::kernel(dir.path(), scripted.clone()).await;
    let mut rx = kernel.subscribe(main.id).await.unwrap();
    kernel
        .submit(main.id, EventId::new(), "continue".into(), Vec::new())
        .await
        .unwrap();
    assert!(matches!(&finish(&mut rx).await.last().unwrap().body,
    EntryBody::RunEnded { end: RunEnd::Failed { failure }, .. } if failure.code == code::PROFILE_UNKNOWN));
    let mut other_rx = kernel.subscribe(other.id).await.unwrap();
    kernel
        .submit(other.id, EventId::new(), "still works".into(), Vec::new())
        .await
        .unwrap();
    assert!(matches!(
        finish(&mut other_rx).await.last().unwrap().body,
        EntryBody::RunEnded {
            end: RunEnd::Completed,
            ..
        }
    ));
    assert!(matches!(
        kernel
            .set_profile(main.id, &"missing".parse().unwrap())
            .await,
        Err(KernelError::UnknownProfile(_))
    ));
    kernel
        .set_profile(main.id, &"default".parse().unwrap())
        .await
        .unwrap();
    kernel
        .submit(main.id, EventId::new(), "recovered".into(), Vec::new())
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
async fn configuration_admission_observes_profile_assignments_made_during_probing() {
    let dir = tempfile::tempdir().unwrap();
    let provider = Arc::new(PausedProvider::new(
        ScriptedProvider::new(vec![reply("OK"), reply("OK")]),
        Some("old-compaction"),
        true,
    ));
    let (kernel, store) =
        kernel_configured(dir.path(), provider.clone(), configured(), vec![], |_| {}).await;
    let session = kernel.open_session("main").await.unwrap();
    let mut entries = kernel.subscribe(session.id).await.unwrap();
    let before = kernel.registry().view().config.registration;
    let mut document = configured();
    document["profile"]
        .as_object_mut()
        .unwrap()
        .remove("alternate");
    document["endpoint"]["reply"]["model"] = "old-compaction".into();
    let apply = submit(
        kernel.registry(),
        configuration_request(&store, document.clone()).await,
    );
    let assign = async {
        provider.entered.notified().await;
        kernel
            .set_profile(session.id, &"alternate".parse().unwrap())
            .await
            .unwrap();
        provider.resume.notify_one();
    };
    let (result, ()) = tokio::join!(apply, assign);
    let Err(RegistryError::Rejected(causes)) = result else {
        panic!("expected profile rejection");
    };
    assert!(
        matches!(causes.as_slice(), [Cause::ProfileInUse { profile, sessions }]
            if profile.as_str() == "alternate" && sessions.iter().map(SessionName::as_str).eq([session.name.as_str()])),
        "{causes:?}"
    );
    assert_eq!(kernel.registry().view().config.registration, before);
    kernel
        .set_profile(session.id, &"default".parse().unwrap())
        .await
        .unwrap();
    // `alternate` stays in use until the Session has consumed its pending commands.
    while !store.pending(session.id).await.unwrap().is_empty() {
        tokio::time::timeout(std::time::Duration::from_secs(15), entries.next())
            .await
            .unwrap()
            .unwrap();
    }
    submit(
        kernel.registry(),
        configuration_request(&store, document).await,
    )
    .await
    .unwrap();
    assert!(matches!(
        kernel
            .set_profile(session.id, &"alternate".parse().unwrap())
            .await,
        Err(KernelError::UnknownProfile(_))
    ));
    kernel.shutdown().await.unwrap();
}

#[tokio::test]
async fn configuration_admission_keeps_every_profile_a_session_may_still_read() {
    let dir = tempfile::tempdir().unwrap();
    let provider = Arc::new(PausedProvider::new(
        ScriptedProvider::new(vec![reply("OK")]),
        None,
        false,
    ));
    let mut base = configured();
    base["profile"]["interim"] = base["profile"]["alternate"].clone();
    let (kernel, store) =
        kernel_configured(dir.path(), provider.clone(), base.clone(), vec![], |_| {}).await;
    let session = kernel.open_session("main").await.unwrap();
    let mut rx = kernel.subscribe(session.id).await.unwrap();
    kernel
        .set_profile(session.id, &"alternate".parse().unwrap())
        .await
        .unwrap();
    provider
        .pause
        .store(true, std::sync::atomic::Ordering::SeqCst);
    kernel
        .submit(session.id, EventId::new(), "work".into(), Vec::new())
        .await
        .unwrap();
    provider.entered.notified().await;
    // The Run committed `alternate`, which its children's Rounds read until its next Round. The
    // commands to `interim` and back to `default` wait for that boundary, which consumes those it
    // has read, so a Round may read `interim` on the way.
    for profile in ["interim", "default"] {
        kernel
            .set_profile(session.id, &profile.parse().unwrap())
            .await
            .unwrap();
    }
    let mut document = base;
    let profiles = document["profile"].as_object_mut().unwrap();
    profiles.remove("alternate");
    profiles.remove("interim");
    let result = submit(
        kernel.registry(),
        configuration_request(&store, document).await,
    )
    .await;
    let Err(RegistryError::Rejected(causes)) = result else {
        panic!("expected profile rejection");
    };
    let stranded: Vec<&str> = causes
        .iter()
        .map(|cause| match cause {
            Cause::ProfileInUse { profile, .. } => profile.as_str(),
            cause => panic!("unexpected cause {cause:?}"),
        })
        .collect();
    assert_eq!(stranded, ["alternate", "interim"]);
    provider.resume.notify_one();
    finish(&mut rx).await;
    kernel.shutdown().await.unwrap();
}

#[tokio::test]
async fn configuration_probes_conflict_with_registration_but_not_trial_promotion() {
    for promote in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let provider = Arc::new(PausedProvider::new(
            ScriptedProvider::new(vec![reply("OK")]),
            Some("old-compaction"),
            true,
        ));
        let (kernel, store) =
            kernel_configured(dir.path(), provider.clone(), configured(), vec![], |_| {}).await;
        let registry = kernel.registry();
        let trial = submit(
            registry,
            source_request(&store, "fixture", FACTORY_BYTES).await,
        )
        .await
        .unwrap()
        .given()
        .remove(0)
        .id;
        let before = registry.view().config.registration;
        let mut document = configured();
        document["endpoint"]["reply"]["model"] = "old-compaction".into();
        let apply = submit(registry, configuration_request(&store, document).await);
        let change = async {
            provider.entered.notified().await;
            if promote {
                for _ in 0..TRIAL_CALLS {
                    registry
                        .report(&named(trial).into(), Verdict::Ok, None)
                        .await
                        .unwrap();
                }
            } else {
                submit(
                    registry,
                    source_request(&store, "fixture", FACTORY_BYTES).await,
                )
                .await
                .unwrap();
            }
            provider.resume.notify_one();
        };
        let (result, ()) = tokio::join!(apply, change);
        if promote {
            assert!(result.is_ok());
            assert!(registry.view().config.registration > before);
        } else {
            assert!(matches!(result, Err(RegistryError::NotNext)));
            assert_eq!(registry.view().config.registration, before);
        }
        kernel.shutdown().await.unwrap();
    }
}

struct PrivateMemories;

#[async_trait]
impl ContextSource for PrivateMemories {
    async fn contribute(&self, _: &ContextQuery) -> Result<OfferedMemories, ContextError> {
        Err(ContextError("private memories must not be queried".into()))
    }
}

struct PublicComposer;

#[async_trait]
impl Composer for PublicComposer {
    async fn compose(
        &self,
        _: &ComposerOptions,
        input: &ComposeInput,
    ) -> Result<Composition, Failure> {
        assert!(input.owner_context.is_none());
        assert_eq!(
            input
                .profile_instructions
                .as_ref()
                .map(RegisteredText::as_str),
            if input.safe_mode.is_some() {
                None
            } else {
                Some("Public role")
            }
        );
        Ok(Composition::Plan(reply_plan(input)))
    }
}

#[tokio::test]
async fn restricted_profiles_filter_requests_and_dispatch_in_both_modes() {
    for safe in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let provider = ScriptedProvider::new(vec![
            calls(vec![call(
                "fs_write",
                r#"{"path":"forbidden.txt","content":"must not be written"}"#,
            )]),
            reply("understood"),
        ]);
        let mut document = configuration();
        document["profile"]["group"] = serde_json::json!({
            "reply": ["reply"], "compaction": ["compaction"],
            "tools": ["fs_list", "message_send"], "owner_context": false, "requires_lifeline": false,
        });
        let (kernel, _) = kernel_configured_composer(
            dir.path(),
            provider.clone(),
            document,
            vec![],
            Arc::new(PublicComposer),
            |deps| deps.memories = Arc::new(PrivateMemories),
        )
        .await;
        register_instructions(
            kernel.registry(),
            &[
                ("AGENTS.md", Some("Private standing instructions")),
                ("profiles/group.md", Some("Public role")),
            ],
        )
        .await;
        kernel.set_safe_mode(safe).await.unwrap();
        let session = kernel.open_session("group").await.unwrap();
        kernel
            .set_profile(session.id, &"group".parse().unwrap())
            .await
            .unwrap();
        let mut rx = kernel.subscribe(session.id).await.unwrap();
        kernel
            .submit(
                session.id,
                EventId::new(),
                "a public question".into(),
                vec![],
            )
            .await
            .unwrap();
        let entries = finish(&mut rx).await;
        let tools: Vec<_> = provider.requests.lock().unwrap()[0]
            .tools
            .iter()
            .map(|tool| tool.name.clone())
            .collect();
        assert_eq!(
            tools,
            if safe {
                vec!["fs_list"]
            } else {
                vec!["fs_list", "message_send"]
            }
        );
        assert!(entries.iter().any(|entry| matches!(&entry.body,
            EntryBody::ToolCallSettled { result: StoredOutcome { outcome: Settlement::Failed { failure }, .. }, .. }
                if failure.code == code::TOOL_UNAVAILABLE)));
        assert!(!dir.path().join("workspace/forbidden.txt").exists());
        kernel.shutdown().await.unwrap();
    }
}

#[tokio::test]
async fn profiles_requiring_the_lifeline_cannot_exclude_its_tools() {
    let dir = tempfile::tempdir().unwrap();
    let (kernel, store) = support::kernel(dir.path(), ScriptedProvider::new(vec![])).await;
    let mut document = configuration();
    document["profile"]["default"]["tools"] = serde_json::json!(["fs_list"]);
    let result = submit(
        kernel.registry(),
        configuration_request(&store, document).await,
    )
    .await;
    assert!(matches!(result, Err(RegistryError::Rejected(causes))
        if matches!(causes.as_slice(), [Cause::Table { error, .. }]
            if error.table == "profile.default" && error.message.contains("shell_exec"))));
    kernel.shutdown().await.unwrap();
}

#[tokio::test]
async fn invalid_profile_names_are_rejected_at_their_configuration_table() {
    let dir = tempfile::tempdir().unwrap();
    let (kernel, store) = support::kernel(dir.path(), ScriptedProvider::new(vec![])).await;
    for name in [
        "",
        ".",
        "..",
        "../escape",
        "has space",
        "tab\tname",
        "control\u{7}",
        "unicode\u{2003}space",
    ] {
        let mut document = configuration();
        document["profile"][name] = document["profile"]["default"].clone();
        let result = submit(
            kernel.registry(),
            configuration_request(&store, document).await,
        )
        .await;
        assert!(matches!(result, Err(RegistryError::Rejected(causes))
            if matches!(causes.as_slice(), [Cause::Table { error, .. }] if error.table == format!("profile.{name}"))));
    }
    kernel.shutdown().await.unwrap();
}
