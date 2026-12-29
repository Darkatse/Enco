use super::*;

fn group(offset: u32, sender: &str, addressed: bool, action: Action) -> Update {
    let mut value = update(offset, action);
    let input = &mut value.input;
    input.direct = false;
    input.addressed = addressed;
    input.sender = Some(sender.into());
    input.sender_name = Some(format!("{sender} display"));
    value
}

async fn group_harness(root: &Path, provider: Arc<ScriptedProvider>) -> Harness {
    let mut document = configuration();
    document["profile"]["group"] = json!({"reply": ["reply"], "compaction": ["compaction"], "tools": [], "owner_context": false, "requires_lifeline": false});
    document["profile"]["second"] = document["profile"]["group"].clone();
    let (kernel, store) = kernel_configured(root, provider, document, vec![], |_| {}).await;
    controlled(kernel, store)
}

#[tokio::test]
async fn groups_quote_bounded_context_and_keep_a_fresh_session_across_creation_profile_changes() {
    let dir = tempfile::tempdir().unwrap();
    let provider = ScriptedProvider::new(vec![reply("owner answer"), reply("still group")]);
    let Harness {
        kernel,
        store,
        adapter,
        updates,
        mut polling,
        mut sending,
        mut fetching,
        ..
    } = group_harness(dir.path(), provider).await;
    let private = kernel.open_session("controlled:chat").await.unwrap();
    let mut policy = settings();
    policy.group_profile = Some("group".parse().unwrap());
    policy.context = 2;
    let channel = start_with(&kernel, &store, &adapter, policy.clone()).await;
    receive(&mut polling).await;
    updates
        .send(vec![
            group(1, "owner", false, Action::Message("oldest".into())),
            group(2, "member", false, photo()),
            group(3, "member", true, Action::Message("background".into())),
            group(4, "owner", true, Action::Message("question".into())),
        ])
        .await
        .unwrap();
    assert_eq!(receive(&mut polling).await, json!(4));
    assert!(fetching.try_recv().is_err());
    let answer = receive(&mut sending).await;
    assert_eq!(answer.text, "owner answer");
    answer.result.send(Ok(())).unwrap();
    let sessions = records_here(&store).await;
    let session = sessions
        .iter()
        .find(|session| session.id != private.id)
        .unwrap();
    assert_eq!(session.profile.as_str(), "group");
    assert!(session.name.starts_with("controlled:chat"));
    assert_eq!(kernel.log(private.id, None).await.unwrap().len(), 0);
    let session_id = session.id;
    let log = kernel.log(session_id, None).await.unwrap();
    let event = log
        .iter()
        .find_map(|entry| match &entry.body {
            EntryBody::EventConsumed { event } => Some(event),
            _ => None,
        })
        .unwrap();
    let EventBody::UserMessage { earlier, .. } = &event.body else {
        panic!("message expected")
    };
    assert_eq!(
        earlier
            .iter()
            .map(|message| message.text.as_str())
            .collect::<Vec<_>>(),
        ["caption", "background"]
    );
    assert_eq!(earlier[0].attachments, ["photo"]);
    assert!(!earlier[0].owner);
    assert_eq!(earlier[0].sender.as_deref(), Some("member"));

    channel.shutdown().await.unwrap();

    // Changing the creation profile does not replace an already routed Session.
    policy.group_profile = Some("second".parse().unwrap());
    let channel = start_with(&kernel, &store, &adapter, policy).await;
    receive(&mut polling).await;
    updates
        .send(vec![group(
            14,
            "owner",
            true,
            Action::Message("after restart".into()),
        )])
        .await
        .unwrap();
    receive(&mut polling).await;
    receive(&mut sending).await.result.send(Ok(())).unwrap();
    assert_eq!(
        records_here(&store)
            .await
            .iter()
            .find(|session| session.id == session_id)
            .unwrap()
            .profile
            .as_str(),
        "group"
    );
    channel.shutdown().await.unwrap();
    kernel.shutdown().await.unwrap();
}

/// A node that copied only a part of what another did has a state older than the last commits. The
/// connection still knows what the group was shown, and finds the Session that was made for it. What
/// was said there before goes along once more, and no more after that.
#[tokio::test]
async fn an_older_state_goes_on_with_what_was_committed_since() {
    let dir = tempfile::tempdir().unwrap();
    let provider = ScriptedProvider::new(vec![reply("one"), reply("two"), reply("three")]);
    let mut h = group_harness(dir.path(), provider).await;
    let mut policy = settings();
    policy.group_profile = Some("group".parse().unwrap());
    policy.context = 2;
    let channel = start_with(&h.kernel, &h.store, &h.adapter, policy.clone()).await;
    receive(&mut h.polling).await;
    let background = group(1, "member", true, Action::Message("background".into()));
    h.updates.send(vec![background]).await.unwrap();
    assert_eq!(receive(&mut h.polling).await, json!(1));
    let database = rusqlite::Connection::open(dir.path().join("enco.db")).unwrap();
    database
        .execute_batch("CREATE TEMP TABLE older AS SELECT * FROM connections")
        .unwrap();
    let ask = |at, text: &str| group(at, "owner", true, Action::Message(text.into()));
    h.updates.send(vec![ask(2, "question")]).await.unwrap();
    assert_eq!(receive(&mut h.polling).await, json!(2));
    let answer = receive(&mut h.sending).await;
    assert_eq!(answer.text, "one");
    answer.result.send(Ok(())).unwrap();
    channel.shutdown().await.unwrap();
    database
        .execute_batch("REPLACE INTO connections SELECT * FROM older")
        .unwrap();

    let channel = start_with(&h.kernel, &h.store, &h.adapter, policy).await;
    assert_eq!(receive(&mut h.polling).await, json!(1));
    for (at, question, expected) in [(3, "and now", "two"), (4, "and then", "three")] {
        h.updates.send(vec![ask(at, question)]).await.unwrap();
        assert_eq!(receive(&mut h.polling).await, json!(at));
        let answer = receive(&mut h.sending).await;
        assert_eq!(answer.text, expected);
        answer.result.send(Ok(())).unwrap();
    }
    channel.shutdown().await.unwrap();
    let sessions = records_here(&h.store).await;
    let [session] = &sessions[..] else {
        panic!("one Session expected")
    };
    let heard = consumed(&h.kernel, session.id).await.into_iter();
    let heard = heard.map(|event| match event.body {
        EventBody::UserMessage { text, earlier, .. } => (text, earlier.len()),
        _ => panic!("message expected"),
    });
    let expected = [("question", 1), ("and now", 1), ("and then", 0)];
    let expected = expected.map(|(text, earlier)| (text.to_owned(), earlier));
    assert_eq!(heard.collect::<Vec<_>>(), expected);
    h.kernel.shutdown().await.unwrap();
}

/// What a connection leaves when it stops between the two steps: the root its request created
/// for the group `chat`, and nothing of the message.
async fn root_without_its_message(kernel: &Kernel) -> SessionRecord {
    let request = enco_kernel::ConversationRoot {
        account: bot(),
        conversation: "chat".into(),
        replaces: None,
        name: "controlled:chat".parse().unwrap(),
        profile: "group".parse().unwrap(),
    };
    kernel.conversation_root(request).await.unwrap()
}

/// The group's first message arrives and is answered; returns the answer.
async fn first_message(h: &mut Harness) -> String {
    let mut policy = settings();
    policy.group_profile = Some("group".parse().unwrap());
    let channel = start_with(&h.kernel, &h.store, &h.adapter, policy).await;
    receive(&mut h.polling).await;
    let question = group(1, "owner", true, Action::Message("question".into()));
    h.updates.send(vec![question]).await.unwrap();
    receive(&mut h.polling).await;
    let sent = receive(&mut h.sending).await;
    sent.result.send(Ok(())).unwrap();
    channel.shutdown().await.unwrap();
    sent.text
}

#[tokio::test]
async fn a_group_keeps_the_root_created_before_its_first_message_was_accepted() {
    let dir = tempfile::tempdir().unwrap();
    let provider = ScriptedProvider::new(vec![reply("answer")]);
    let mut h = group_harness(dir.path(), provider).await;
    let created = root_without_its_message(&h.kernel).await;
    assert_eq!(first_message(&mut h).await, "answer");
    // The message went to that root, and the conversation started no other.
    let sessions = records_here(&h.store).await;
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].id, created.id);
    assert!(!h.kernel.log(created.id, None).await.unwrap().is_empty());
    h.kernel.shutdown().await.unwrap();
}

#[tokio::test]
async fn a_group_whose_root_was_archived_before_its_first_message_gets_the_next_one() {
    let dir = tempfile::tempdir().unwrap();
    let provider = ScriptedProvider::new(vec![reply("answer")]);
    let mut h = group_harness(dir.path(), provider).await;
    let created = root_without_its_message(&h.kernel).await;
    h.kernel.archive(&created.id.to_string()).await.unwrap();
    // The message is answered, not refused: it went to the root that took over the name.
    assert_eq!(first_message(&mut h).await, "answer");
    let next = h.kernel.find_session("controlled:chat").await.unwrap();
    assert_ne!(next.id, created.id);
    assert!(!h.kernel.log(next.id, None).await.unwrap().is_empty());
    h.kernel.shutdown().await.unwrap();
}

#[tokio::test]
async fn only_new_owner_commands_open_groups_and_member_sources_survive_backtrack() {
    let dir = tempfile::tempdir().unwrap();
    let provider = ScriptedProvider::new(vec![reply("member answer"), reply("back again")]);
    let Harness {
        kernel,
        store,
        adapter,
        updates,
        mut polling,
        mut sending,
        ..
    } = group_harness(dir.path(), provider.clone()).await;
    let mut policy = settings();
    policy.group_profile = Some("group".parse().unwrap());
    let channel = start_with(&kernel, &store, &adapter, policy).await;
    receive(&mut polling).await;
    let mut open = group(5, "owner", true, Action::Everyone(Some(true)));
    open.key = "open".into();
    updates
        .send(vec![
            open,
            group(6, "member", true, Action::Message("member question".into())),
        ])
        .await
        .unwrap();
    let receipt = receive(&mut sending).await;
    assert_eq!(
        receipt.text,
        "Everyone in this group can now ask the Agent."
    );
    receipt.result.send(Ok(())).unwrap();
    assert_eq!(receive(&mut polling).await, json!(6));
    let answer = receive(&mut sending).await;
    assert_eq!(answer.text, "member answer");
    answer.result.send(Ok(())).unwrap();
    let session_id = records_here(&store).await[0].id;
    let log = kernel.log(session_id, None).await.unwrap();
    let member = log.iter().find_map(|entry| match &entry.body { EntryBody::EventConsumed { event } if matches!(&event.source, EventSource::Channel { message, .. } if message == "6") => Some(event), _ => None }).unwrap();
    assert!(
        matches!(&member.source, EventSource::Channel { owner: false, sender_name: Some(name), .. } if name == "member display")
    );
    assert!(matches!(&member.body, EventBody::UserMessage { earlier, .. } if earlier.is_empty()));

    updates
        .send(vec![
            group(7, "member", true, Action::SelectSession("private".into())),
            group(8, "owner", true, Action::Sessions),
        ])
        .await
        .unwrap();
    assert_eq!(receive(&mut polling).await, json!(8));
    // A member's command expects no answer, so it is ignored rather than refused.
    let receipt = receive(&mut sending).await;
    assert_eq!(receipt.text, "A group chat always uses its own Session.");
    receipt.result.send(Ok(())).unwrap();
    let mut replay = group(10, "owner", true, Action::Everyone(Some(true)));
    replay.key = "open".into();
    updates
        .send(vec![
            group(9, "owner", true, Action::Everyone(Some(false))),
            replay,
            group(11, "member", true, Action::Message("closed".into())),
            group(12, "owner", true, Action::Everyone(None)),
        ])
        .await
        .unwrap();
    let receipt = receive(&mut sending).await;
    assert_eq!(
        receipt.text,
        "Only you can ask the Agent in this group now."
    );
    receipt.result.send(Ok(())).unwrap();
    let receipt = receive(&mut sending).await;
    assert_eq!(receipt.text, "Only you can ask the Agent in this group.");
    receipt.result.send(Ok(())).unwrap();
    assert_eq!(receive(&mut polling).await, json!(12));
    assert_eq!(provider.requests.lock().unwrap().len(), 1);
    let mut back = group(13, "owner", true, Action::Backtrack);
    back.input.reply_to = Some("6".into());
    updates.send(vec![back]).await.unwrap();
    receive(&mut polling).await;
    let receipt = receive(&mut sending).await;
    assert_eq!(receipt.text, "Back at that message; replying again.");
    receipt.result.send(Ok(())).unwrap();
    receive(&mut sending).await.result.send(Ok(())).unwrap();
    channel.shutdown().await.unwrap();

    kernel.shutdown().await.unwrap();
}

#[tokio::test]
async fn shutdown_cancels_an_attachment_read_and_groups_without_a_profile_explain_the_setting() {
    let dir = tempfile::tempdir().unwrap();
    let Harness {
        kernel,
        store,
        adapter,
        updates,
        mut polling,
        mut sending,
        mut fetching,
        ..
    } = harness(dir.path(), ScriptedProvider::new(vec![])).await;
    let channel = start(&kernel, &store, &adapter).await;
    receive(&mut polling).await;
    updates
        .send(vec![group(1, "owner", true, photo())])
        .await
        .unwrap();
    // The reader fetches for every message that may drive a Session; the connection refuses it.
    receive(&mut fetching)
        .await
        .result
        .send(Ok(fetched(Err("not needed"))))
        .unwrap();
    receive(&mut polling).await;
    let receipt = receive(&mut sending).await;
    assert_eq!(
        receipt.text,
        "Set group_profile for this connection to use the Agent in group chats."
    );
    receipt.result.send(Ok(())).unwrap();
    updates.send(vec![update(2, photo())]).await.unwrap();
    let fetch = receive(&mut fetching).await;
    tokio::time::timeout(Duration::from_secs(10), channel.shutdown())
        .await
        .unwrap()
        .unwrap();
    assert!(fetch.result.is_closed());
    assert!(records_here(&store).await.is_empty());
    kernel.shutdown().await.unwrap();
}

#[tokio::test]
async fn a_rejected_protocol_state_resets_once_and_duplicate_commands_advance_the_cursor() {
    let dir = tempfile::tempdir().unwrap();
    let provider = ScriptedProvider::new(vec![reply("later answer")]);
    let Harness {
        kernel,
        store,
        adapter,
        updates,
        mut polling,
        mut sending,
        ..
    } = harness(dir.path(), provider.clone()).await;
    let command = |offset, name: &str| {
        let mut value = update(offset, Action::SelectSession(name.into()));
        value.key = format!("select-{offset}");
        value
    };
    let channel = start(&kernel, &store, &adapter).await;
    receive(&mut polling).await;
    updates
        .send(vec![command(1, "work"), command(2, "later")])
        .await
        .unwrap();
    for _ in 0..2 {
        receive(&mut sending).await.result.send(Ok(())).unwrap();
    }
    assert_eq!(receive(&mut polling).await, json!(2));
    channel.shutdown().await.unwrap();
    *adapter.invalid_state.lock().await = Some(Some(json!(2)));
    let channel = start(&kernel, &store, &adapter).await;
    assert_eq!(receive(&mut polling).await, json!(2));
    assert_eq!(receive(&mut polling).await, Value::Null);
    assert!(store.connection_state(&bot()).await.unwrap().unwrap()["protocol"].is_null());
    updates
        .send(vec![command(1, "work"), command(2, "later")])
        .await
        .unwrap();
    assert_eq!(receive(&mut polling).await, json!(2));
    assert!(sending.try_recv().is_err());
    updates
        .send(vec![update(3, Action::Message("new input".into()))])
        .await
        .unwrap();
    assert_eq!(receive(&mut polling).await, json!(3));
    let answer = receive(&mut sending).await;
    assert_eq!(answer.text, "later answer");
    answer.result.send(Ok(())).unwrap();
    let work = kernel.open_session("work").await.unwrap();
    let later = kernel.open_session("later").await.unwrap();
    assert!(kernel.log(work.id, None).await.unwrap().is_empty());
    assert!(kernel.log(later.id, None).await.unwrap().iter().any(|entry| matches!(&entry.body, EntryBody::EventConsumed { event } if matches!(&event.body, EventBody::UserMessage { text, .. } if text == "new input"))));
    assert_eq!(provider.requests.lock().unwrap().len(), 1);
    channel.shutdown().await.unwrap();
    kernel.shutdown().await.unwrap();
}

#[tokio::test]
async fn archived_group_routes_create_fresh_sessions_with_transcribed_root_names() {
    let dir = tempfile::tempdir().unwrap();
    let provider =
        ScriptedProvider::new(vec![reply("first group reply"), reply("fresh group reply")]);
    let Harness {
        kernel,
        store,
        adapter,
        updates,
        mut polling,
        mut sending,
        ..
    } = group_harness(dir.path(), provider.clone()).await;
    let mut policy = settings();
    policy.group_profile = Some("group".parse().unwrap());
    let channel = start_with(&kernel, &store, &adapter, policy).await;
    receive(&mut polling).await;
    let mut first = group(
        1,
        "owner",
        true,
        Action::Message("old group question".into()),
    );
    first.input.conversation = "chat/room name".into();
    updates.send(vec![first]).await.unwrap();
    receive(&mut polling).await;
    receive(&mut sending).await.result.send(Ok(())).unwrap();
    let original = kernel
        .find_session("controlled:chat-room-name")
        .await
        .unwrap();
    assert!(original.name.is_root());
    assert!(original.parent.is_none());
    kernel.archive(&original.id.to_string()).await.unwrap();
    // Its identity still finds it, and says it is archived.
    assert!(matches!(
        kernel.open_session(&original.id.to_string()).await,
        Err(enco_kernel::KernelError::Lookup(
            enco_kernel::SessionLookupError::Archived(_)
        ))
    ));
    // Whoever asks, the halt that stops an archived root comes from the control plane.
    let log = kernel.log(original.id, None).await.unwrap();
    assert!(log.iter().any(|entry| matches!(
        &entry.body,
        EntryBody::EventConsumed { event }
            if event.source == EventSource::ControlPlane && matches!(event.body, EventBody::Halt(_))
    )));
    let mut second = group(
        2,
        "owner",
        true,
        Action::Message("new group question".into()),
    );
    second.input.conversation = "chat/room name".into();
    updates.send(vec![second]).await.unwrap();
    receive(&mut polling).await;
    let mut responses = Vec::new();
    for _ in 0..2 {
        let sent = receive(&mut sending).await;
        responses.push(sent.text);
        sent.result.send(Ok(())).unwrap();
    }
    assert_eq!(
        responses
            .iter()
            .filter(|text| *text != "fresh group reply")
            .count(),
        1
    );
    let replacement = kernel
        .find_session("controlled:chat-room-name")
        .await
        .unwrap();
    assert_ne!(replacement.id, original.id);
    assert_eq!(replacement.profile.as_str(), "group");
    assert!(
        !provider.requests.lock().unwrap()[1]
            .messages
            .iter()
            .any(|message| message.joined_text() == "old group question")
    );
    assert!(matches!(
        channel.status().await.unwrap().state,
        ChannelState::Running
    ));
    channel.shutdown().await.unwrap();
    kernel.shutdown().await.unwrap();
}

/// A node goes on with a group from before the group had its Session. Commands find that Session as
/// a message does, and what it says there again is not taken for another's.
#[tokio::test]
async fn a_group_has_its_session_though_the_state_does_not_say_so() {
    let dir = tempfile::tempdir().unwrap();
    let provider = ScriptedProvider::new(vec![reply("one"), reply("two")]);
    let mut h = group_harness(dir.path(), provider).await;
    let mut policy = settings();
    policy.group_profile = Some("group".parse().unwrap());
    let channel = start_with(&h.kernel, &h.store, &h.adapter, policy.clone()).await;
    receive(&mut h.polling).await;
    let question = group(1, "owner", true, Action::Message("question".into()));
    conversation::command(&mut h, question).await;
    channel.shutdown().await.unwrap();
    let database = rusqlite::Connection::open(dir.path().join("enco.db")).unwrap();
    database
        .execute_batch(
            "DELETE FROM connections; DELETE FROM connection_commits WHERE update_key IS NULL;",
        )
        .unwrap();

    let channel = start_with(&h.kernel, &h.store, &h.adapter, policy).await;
    let again = receive(&mut h.sending).await;
    assert_eq!(again.text, "one");
    again.result.send(Ok(())).unwrap();
    receive(&mut h.polling).await;
    let mut back = group(2, "owner", true, Action::Backtrack);
    back.input.reply_to = Some(again.id);
    let (receipt, _) = conversation::command(&mut h, back).await;
    assert!(receipt.starts_with("Back at that message."), "{receipt}");
    let next = group(3, "owner", true, Action::Message("and now".into()));
    let (answer, _) = conversation::command(&mut h, next).await;
    assert_eq!(answer, "two");
    assert_eq!(records_here(&h.store).await.len(), 1);
    channel.shutdown().await.unwrap();
    h.kernel.shutdown().await.unwrap();
}
