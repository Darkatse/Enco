use super::*;
use crate::support::sides;

#[tokio::test]
async fn archive_listing_and_invalid_child_selection_are_receipts_not_connection_failures() {
    let dir = tempfile::tempdir().unwrap();
    let provider = ScriptedProvider::new(vec![reply("before archive"), reply("after archive")]);
    let Harness {
        deps,
        kernel,
        store,
        adapter,
        updates,
        mut polling,
        mut sending,
        ..
    } = harness(dir.path(), provider).await;
    let channel = start(&deps, &adapter).await;
    receive(&mut polling).await;
    updates
        .send(vec![update(1, Action::Message("hello".into()))])
        .await
        .unwrap();
    receive(&mut polling).await;
    receive(&mut sending).await.result.send(Ok(())).unwrap();
    let original = kernel.find_session("main").await.unwrap();
    updates
        .send(vec![update(2, Action::Archive(None))])
        .await
        .unwrap();
    receive(&mut polling).await;
    let listing = receive(&mut sending).await;
    assert!(listing.text.contains("main"));
    listing.result.send(Ok(())).unwrap();
    assert!(
        store
            .session(original.id)
            .await
            .unwrap()
            .unwrap()
            .archived_at
            .is_none()
    );
    for (offset, name) in [(3, "main/missing"), (4, "invalid name")] {
        updates
            .send(vec![update(offset, Action::SelectSession(name.into()))])
            .await
            .unwrap();
        receive(&mut polling).await;
        receive(&mut sending).await.result.send(Ok(())).unwrap();
        assert!(matches!(
            channel.status().await.unwrap().state,
            ChannelState::Running
        ));
    }
    assert!(matches!(
        kernel.find_session("main/missing").await,
        Err(enco_kernel::KernelError::Lookup(
            enco_kernel::SessionLookupError::Unknown(_)
        ))
    ));
    kernel.archive(&original.id.to_string()).await.unwrap();
    updates
        .send(vec![update(
            5,
            Action::Message("route after archive".into()),
        )])
        .await
        .unwrap();
    receive(&mut polling).await;
    let mut responses = Vec::new();
    for _ in 0..2 {
        let sent = receive(&mut sending).await;
        responses.push(sent.text);
        sent.result.send(Ok(())).unwrap();
    }
    // The owner is told where the conversation goes now, besides the reply itself.
    assert_eq!(
        responses
            .iter()
            .filter(|text| *text != "after archive")
            .count(),
        1
    );
    assert_ne!(kernel.find_session("main").await.unwrap().id, original.id);
    assert!(matches!(
        channel.status().await.unwrap().state,
        ChannelState::Running
    ));
    channel.shutdown().await.unwrap();
    // Restoring a connection that followed archived identities must also remain healthy.
    let channel = start(&deps, &adapter).await;
    receive(&mut polling).await;
    updates
        .send(vec![update(6, Action::Sessions)])
        .await
        .unwrap();
    receive(&mut polling).await;
    receive(&mut sending).await.result.send(Ok(())).unwrap();
    assert!(matches!(
        channel.status().await.unwrap().state,
        ChannelState::Running
    ));
    channel.shutdown().await.unwrap();
    kernel.shutdown().await.unwrap();
}

#[tokio::test]
async fn named_archive_stops_following_and_halt_without_a_route_only_reports_absence() {
    let dir = tempfile::tempdir().unwrap();
    let provider = ScriptedProvider::new(vec![reply("first")]);
    let Harness {
        deps,
        kernel,
        store,
        adapter,
        updates,
        mut polling,
        mut sending,
        ..
    } = harness(dir.path(), provider).await;
    let channel = start(&deps, &adapter).await;
    receive(&mut polling).await;
    updates
        .send(vec![update(1, Action::Halt(None))])
        .await
        .unwrap();
    receive(&mut polling).await;
    receive(&mut sending).await.result.send(Ok(())).unwrap();
    assert!(kernel.sessions().await.unwrap().is_empty());
    updates
        .send(vec![update(2, Action::Message("hello".into()))])
        .await
        .unwrap();
    receive(&mut polling).await;
    receive(&mut sending).await.result.send(Ok(())).unwrap();
    let main = kernel.find_session("main").await.unwrap();
    updates
        .send(vec![update(3, Action::Halt(None))])
        .await
        .unwrap();
    receive(&mut polling).await;
    receive(&mut sending).await.result.send(Ok(())).unwrap();
    assert!(store.pending(main.id).await.unwrap().is_empty());
    assert!(
        store
            .session(main.id)
            .await
            .unwrap()
            .unwrap()
            .archived_at
            .is_none()
    );
    updates
        .send(vec![update(4, Action::Archive(Some("main".into())))])
        .await
        .unwrap();
    receive(&mut polling).await;
    receive(&mut sending).await.result.send(Ok(())).unwrap();
    assert!(
        store
            .session(main.id)
            .await
            .unwrap()
            .unwrap()
            .archived_at
            .is_some()
    );
    let other = kernel.open_session("other").await.unwrap();
    updates
        .send(vec![update(5, Action::Sessions)])
        .await
        .unwrap();
    receive(&mut polling).await;
    let listing = receive(&mut sending).await;
    assert!(listing.text.contains(other.name.as_str()));
    assert!(!listing.text.contains(main.name.as_str()));
    listing.result.send(Ok(())).unwrap();
    assert!(matches!(
        channel.status().await.unwrap().state,
        ChannelState::Running
    ));
    channel.shutdown().await.unwrap();
    kernel.shutdown().await.unwrap();
}

async fn prompt(queue: &mut mpsc::UnboundedReceiver<Prompt>) -> Prompt {
    tokio::time::timeout(Duration::from_secs(15), queue.recv())
        .await
        .unwrap()
        .unwrap()
}

#[tokio::test]
async fn owner_takes_over_a_child_in_a_conversation_without_waking_its_parent() {
    let dir = tempfile::tempdir().unwrap();
    let mut document = configuration();
    document["endpoint"]["worker"] = document["endpoint"]["reply"].clone();
    document["endpoint"]["worker"]["model"] = "worker".into();
    document["profile"]["worker"] = json!({"reply": ["worker"], "compaction": ["compaction"]});
    let (to_fixture, mut fixture) = mpsc::unbounded_channel();
    let (to_worker, mut worker) = mpsc::unbounded_channel();
    let queues = ProviderQueues(std::collections::HashMap::from([
        ("fixture".to_owned(), to_fixture),
        ("worker".to_owned(), to_worker),
    ]));
    let Harness {
        deps,
        kernel,
        store,
        adapter,
        updates,
        mut polling,
        mut sending,
        ..
    } = harness_configured(dir.path(), Arc::new(queues), document).await;
    let channel = start(&deps, &adapter).await;
    receive(&mut polling).await;
    updates
        .send(vec![update(1, Action::Message("delegate".into()))])
        .await
        .unwrap();
    receive(&mut polling).await;
    let task = json!({"to": "research", "text": "task", "profile": "worker"});
    prompt(&mut fixture)
        .await
        .respond(calls(vec![call("session_send", &task.to_string())]));
    let child_first = prompt(&mut worker).await;
    prompt(&mut fixture).await.respond(reply("delegated"));
    receive(&mut sending).await.result.send(Ok(())).unwrap();
    child_first.respond(reply("for main"));
    prompt(&mut fixture)
        .await
        .respond(crate::silence::skip("noted"));
    updates
        .send(vec![update(
            2,
            Action::SelectSession("main/research".into()),
        )])
        .await
        .unwrap();
    receive(&mut polling).await;
    receive(&mut sending).await.result.send(Ok(())).unwrap();
    updates
        .send(vec![update(3, Action::Message("hi child".into()))])
        .await
        .unwrap();
    receive(&mut polling).await;
    prompt(&mut worker).await.respond(reply("for owner"));
    // The child's reply comes back to this conversation, as from the Session it routes to.
    let sent = receive(&mut sending).await;
    assert_eq!(sent.text, "for owner");
    sent.result.send(Ok(())).unwrap();
    // The reply went to the owner in the same commit that ended the Round, so the parent holds
    // only the report from before they spoke.
    let main = kernel.find_session("main").await.unwrap();
    let mut reports = store.pending(main.id).await.unwrap();
    reports.extend(consumed(&kernel, main.id).await);
    assert_eq!(
        reports
            .iter()
            .filter(|event| matches!(event.source, EventSource::Child(_)))
            .count(),
        1
    );
    channel.shutdown().await.unwrap();
    kernel.shutdown().await.unwrap();
}

/// The connection accepts the update that brings a halt together with the halt, so a host that
/// stops has either both or gets the update again: no halt is lost.
#[tokio::test]
async fn a_halt_is_accepted_with_the_update_that_brings_it() {
    let dir = tempfile::tempdir().unwrap();
    let provider = ScriptedProvider::new(vec![reply("first")]);
    let mut h = harness(dir.path(), provider).await;
    let channel = start(&h.deps, &h.adapter).await;
    receive(&mut h.polling).await;
    let message = Action::Message("hello".into());
    let (text, _) = conversation::command(&mut h, update(1, message)).await;
    assert_eq!(text, "first");
    // An update without its halt is refused, which would stop the connection.
    let db = rusqlite::Connection::open(store_paths(dir.path()).db).unwrap();
    db.execute_batch(
        "CREATE TRIGGER refuse_lone_update BEFORE INSERT ON connection_commits
         WHEN NEW.update_key IS NOT NULL
          AND NOT EXISTS(SELECT 1 FROM inbox WHERE json_extract(event,'$.body.kind')='halt')
         BEGIN SELECT RAISE(ABORT, 'an update without its halt'); END;",
    )
    .unwrap();
    let (text, _) = conversation::command(&mut h, update(2, Action::Halt(None))).await;
    assert_eq!(text, "Halted `main` and its children.");
    channel.shutdown().await.unwrap();
    h.kernel.shutdown().await.unwrap();
}

#[tokio::test]
async fn halting_and_archiving_a_stopped_session_answer_the_owner_and_keep_the_connection() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = factory_runtime(fixture(
        ScriptedProvider::new(vec![]),
        ScriptedProvider::new(vec![]),
    ));
    let (development, registry, store) =
        scripted_home(dir.path(), runtime, configuration(), vec![]).await;
    let broken = support::root_named(&store, "broken").await;
    // A future Log body is valid JSON but unreadable, so this Session's actor stops on start.
    rusqlite::Connection::open(dir.path().join("enco.db"))
        .unwrap()
        .execute(
            "INSERT INTO log(session_id,epoch,seq,at,body) VALUES (?,1,1,?,?)",
            rusqlite::params![
                broken.id.to_string(),
                broken.created_at.to_rfc3339(),
                r#"{"kind":"future_record"}"#
            ],
        )
        .unwrap();
    let background = background_commands(&store, dir.path());
    let deps = kernel_deps_with(
        dir.path(),
        store.clone(),
        registry,
        None,
        Some(development),
        background.clone(),
    )
    .await;
    let kernel = Arc::new(Kernel::start(deps).await.unwrap());
    let Harness {
        deps,
        kernel,
        adapter,
        updates,
        mut polling,
        mut sending,
        ..
    } = controlled(channel_deps(&kernel, &store, &background));
    let channel = start(&deps, &adapter).await;
    receive(&mut polling).await;
    updates
        .send(vec![update(1, Action::Halt(Some("broken".into())))])
        .await
        .unwrap();
    receive(&mut polling).await;
    receive(&mut sending).await.result.send(Ok(())).unwrap();
    assert!(matches!(
        channel.status().await.unwrap().state,
        ChannelState::Running
    ));
    // The halt stays recorded for when the Session runs again.
    assert!(
        store
            .pending(broken.id)
            .await
            .unwrap()
            .iter()
            .any(|event| matches!(event.body, EventBody::Halt(_)))
    );
    // Its archive waits for no actor either: the name is free once the owner is answered.
    updates
        .send(vec![update(2, Action::Archive(Some("broken".into())))])
        .await
        .unwrap();
    receive(&mut polling).await;
    receive(&mut sending).await.result.send(Ok(())).unwrap();
    assert!(matches!(
        channel.status().await.unwrap().state,
        ChannelState::Running
    ));
    assert_ne!(kernel.open_session("broken").await.unwrap().id, broken.id);
    channel.shutdown().await.unwrap();
    kernel.shutdown().await.unwrap();
}

/// The channel is stopped while a message waits for a Session that works on something else. The
/// Session answers it and is archived. The answer is delivered once the channel is back, and the
/// connection has nothing more to do with the Session then.
#[tokio::test]
async fn what_a_session_answered_before_its_archive_is_delivered_later() {
    let dir = tempfile::tempdir().unwrap();
    let (provider, [mut prompts, _backup]) = sides::provider();
    let mut h = harness(dir.path(), provider).await;
    let channel = start(&h.deps, &h.adapter).await;
    receive(&mut h.polling).await;
    conversation::command(&mut h, update(1, Action::SelectSession("work".into()))).await;
    let work = h.kernel.find_session("work").await.unwrap();
    let errand = Event {
        id: EventId::new(),
        session: work.id,
        source: EventSource::Cli,
        body: EventBody::UserMessage {
            text: "take your time".into(),
            attachments: vec![],
            unviewable: vec![],
            earlier: vec![],
            quote: None,
        },
        received_at: Utc::now(),
    };
    h.kernel.accept(&[errand], None).await.unwrap();
    let busy = receive(&mut prompts).await;
    let question = update(2, Action::Message("how far is it".into()));
    h.updates.send(vec![question]).await.unwrap();
    receive(&mut h.polling).await;
    channel.shutdown().await.unwrap();
    let mut entries = h.kernel.subscribe(work.id).await.unwrap();
    busy.respond(reply("done"));
    receive(&mut prompts).await.respond(reply("two hours"));
    finish(&mut entries).await;
    h.kernel.archive("work").await.unwrap();

    let channel = start(&h.deps, &h.adapter).await;
    let answer = receive(&mut h.sending).await;
    assert_eq!(answer.text, "two hours");
    answer.result.send(Ok(())).unwrap();
    let let_go = |state: &Value| state["followed"] == json!({});
    children::state_where(&h, let_go).await;
    channel.shutdown().await.unwrap();
    let account = bot();
    let to_follow = h.store.sessions_to_follow(&account, SessionChange::Any);
    assert!(to_follow.await.unwrap().is_empty());
    assert!(h.sending.try_recv().is_err());
    h.kernel.shutdown().await.unwrap();
}
