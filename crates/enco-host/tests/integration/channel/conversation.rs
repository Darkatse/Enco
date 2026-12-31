//! Conversation commands exercise the real acceptance boundary and the next Run's composition.
use super::*;
use enco_kernel::{ComposeInput, Composer, ComposerOptions, Composition, ContextUsage};

pub(super) async fn command(h: &mut Harness, input: Update) -> (String, String) {
    h.updates.send(vec![input]).await.unwrap();
    receive(&mut h.polling).await;
    let sent = receive(&mut h.sending).await;
    sent.result.send(Ok(())).unwrap();
    (sent.text, sent.id)
}

/// Waits until the Session consumes a backtrack; its receipt only says it was accepted.
async fn backtracked(entries: &mut LogReader) {
    tokio::time::timeout(Duration::from_secs(15), async {
        while !matches!(
            entries.next().await.unwrap().unwrap().body,
            EntryBody::EventConsumed { event } if matches!(event.body, EventBody::Backtrack { .. })
        ) {}
    })
    .await
    .unwrap();
}

/// What the conversation of `main` has come to, as the kernel has it.
async fn context(h: &Harness) -> ContextUsage {
    let main = h.kernel.open_session("main").await.unwrap();
    h.kernel.session_overview(main.id).await.unwrap().context
}

#[derive(Default)]
struct RequestedComposer(std::sync::Mutex<Vec<ComposeInput>>);

#[async_trait]
impl Composer for RequestedComposer {
    async fn compose(
        &self,
        _: &ComposerOptions,
        input: &ComposeInput,
    ) -> Result<Composition, Failure> {
        self.0.lock().unwrap().push(input.clone());
        if input.compaction_requested
            && let (Some(target), Some(upto)) =
                (&input.compaction, input.transcript.round_ends.last())
        {
            return Ok(compaction(*upto, target, "summarize"));
        }
        Ok(Composition::Plan(reply_plan(input)))
    }
}

#[tokio::test]
async fn main_commands_work_before_routing_and_empty_conversations_do_not_request_compaction() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(dir.path(), ScriptedProvider::new(vec![])).await;
    let channel = start(&h.deps, &h.adapter).await;
    receive(&mut h.polling).await;
    // A command never creates a Session, `main` included.
    command(&mut h, update(0, Action::Status)).await;
    assert!(h.kernel.sessions().await.unwrap().is_empty());
    h.kernel.open_session("main").await.unwrap();
    command(&mut h, update(1, Action::Compact)).await;
    assert!(!context(&h).await.compaction_requested);
    // It is as empty after a clear.
    command(&mut h, update(2, Action::Clear)).await;
    command(&mut h, update(3, Action::Compact)).await;
    assert!(!context(&h).await.compaction_requested);
    channel.shutdown().await.unwrap();
    h.kernel.shutdown().await.unwrap();
}

#[tokio::test]
async fn clear_preserves_identity_and_backtrack_to_the_previous_reply_does_not_run() {
    let dir = tempfile::tempdir().unwrap();
    let provider = ScriptedProvider::new(vec![reply("first answer"), reply("fresh answer")]);
    let mut h = harness(dir.path(), provider.clone()).await;
    let channel = start(&h.deps, &h.adapter).await;
    receive(&mut h.polling).await;
    let (_, reply_id) = command(&mut h, update(1, Action::Message("before clear".into()))).await;
    let before = h.kernel.open_session("main").await.unwrap();
    let mut entries = h.kernel.subscribe(before.id).await.unwrap();
    command(&mut h, update(2, Action::Clear)).await;
    backtracked(&mut entries).await;
    let after = h.kernel.session(before.id).await.unwrap();
    assert_eq!(after, before);
    let mut back = update(3, Action::Backtrack);
    back.input.reply_to = Some(reply_id);
    command(&mut h, back).await;
    backtracked(&mut entries).await;
    assert!(context(&h).await.last_request.is_some());
    assert_eq!(provider.requests.lock().unwrap().len(), 1);
    command(&mut h, update(4, Action::Clear)).await;
    backtracked(&mut entries).await;
    assert!(context(&h).await.last_request.is_none());
    command(&mut h, update(5, Action::Message("after clear".into()))).await;
    channel.shutdown().await.unwrap();
    {
        let requests = provider.requests.lock().unwrap();
        let text = requests[1]
            .messages
            .iter()
            .map(Message::joined_text)
            .collect::<Vec<_>>()
            .join("\n");
        assert!(!text.contains("before clear") && !text.contains("first answer"));
        assert!(text.contains("after clear"));
    }
    h.kernel.shutdown().await.unwrap();
}

#[tokio::test]
async fn a_command_after_its_session_is_archived_says_where_the_conversation_goes_now() {
    let dir = tempfile::tempdir().unwrap();
    let provider = ScriptedProvider::new(vec![reply("answer")]);
    let mut h = harness(dir.path(), provider).await;
    let channel = start(&h.deps, &h.adapter).await;
    receive(&mut h.polling).await;
    h.kernel.open_session("main").await.unwrap();
    command(&mut h, update(1, Action::SelectSession("work".into()))).await;
    let work = h.kernel.find_session("work").await.unwrap();
    h.kernel.archive(&work.id.to_string()).await.unwrap();
    let (cleared, _) = command(&mut h, update(2, Action::Clear)).await;
    assert!(
        cleared.contains("`work`") && cleared.contains("`main`"),
        "{cleared}"
    );
    // The clear went to `main`, whether or not its actor has consumed it yet.
    let main = h.kernel.open_session("main").await.unwrap();
    let pending = h.store.pending(main.id).await.unwrap();
    let log = h.kernel.log(main.id, None).await.unwrap();
    let consumed = log.iter().filter_map(|entry| match &entry.body {
        EntryBody::EventConsumed { event } => Some(event),
        _ => None,
    });
    assert!(
        pending
            .iter()
            .chain(consumed)
            .any(|event| event.body == EventBody::Backtrack { to: None })
    );
    let (answer, _) = command(&mut h, update(3, Action::Message("hello".into()))).await;
    assert_eq!(answer, "answer");
    channel.shutdown().await.unwrap();
    h.kernel.shutdown().await.unwrap();
}

#[tokio::test]
async fn compaction_is_pending_until_the_first_round_of_the_next_run_and_clear_discards_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut measured = reply("first answer").unwrap();
    measured.usage = Usage {
        input_tokens: 61_200,
        output_tokens: 20,
        cached_input_tokens: Some(56_304),
    };
    let provider = ScriptedProvider::new(vec![
        Ok(measured),
        reply("summary"),
        calls(vec![call("fs_read", r#"{"path":"note.txt"}"#)]),
        reply("after tool"),
        reply("fresh"),
    ]);
    let composer = Arc::new(RequestedComposer::default());
    let mut h = harness_with(
        dir.path(),
        provider.clone(),
        configuration(),
        composer.clone(),
        |_| {},
    )
    .await;
    std::fs::write(dir.path().join("workspace/note.txt"), "note").unwrap();
    let channel = start(&h.deps, &h.adapter).await;
    receive(&mut h.polling).await;
    command(&mut h, update(1, Action::Message("first input".into()))).await;
    command(&mut h, update(2, Action::Compact)).await;
    let (status, _) = command(&mut h, update(3, Action::Status)).await;
    for fact in ["61.2k", "128k", "47%", "92%"] {
        assert!(status.contains(fact), "{status}");
    }
    assert!(context(&h).await.compaction_requested);
    command(&mut h, update(4, Action::Message("continue".into()))).await;
    assert!(!context(&h).await.compaction_requested);
    {
        let inputs = composer.0.lock().unwrap();
        let requested: Vec<_> = inputs
            .iter()
            .filter(|input| input.compaction_requested)
            .collect();
        assert_eq!(requested.len(), 1);
        assert_eq!(requested[0].transcript.round_ends.len(), 1);
    }
    command(&mut h, update(5, Action::Compact)).await;
    command(&mut h, update(6, Action::Clear)).await;
    command(
        &mut h,
        update(7, Action::Message("new conversation".into())),
    )
    .await;
    channel.shutdown().await.unwrap();
    assert_eq!(
        composer
            .0
            .lock()
            .unwrap()
            .iter()
            .filter(|input| input.compaction_requested)
            .count(),
        1
    );
    h.kernel.shutdown().await.unwrap();
}

#[tokio::test]
async fn commands_in_unrouted_groups_or_topics_never_create_sessions() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(dir.path(), ScriptedProvider::new(vec![])).await;
    let channel = start(&h.deps, &h.adapter).await;
    receive(&mut h.polling).await;
    for direct in [true, false] {
        for (offset, action) in [
            (1, Action::Status),
            (2, Action::Compact),
            (3, Action::Clear),
        ] {
            let mut input = update(offset, action);
            input.input.direct = direct;
            input.input.realm = Some("realm".into());
            let (text, _) = command(&mut h, input).await;
            // Only a group needs the setting.
            assert_eq!(text.contains("group_profile"), !direct, "{text}");
        }
    }
    channel.shutdown().await.unwrap();
    assert!(h.kernel.sessions().await.unwrap().is_empty());
    h.kernel.shutdown().await.unwrap();
}

/// The conversation goes to `main`, which talked with the owner elsewhere so far.
#[tokio::test]
async fn compact_works_where_nothing_was_asked_from_here() {
    let dir = tempfile::tempdir().unwrap();
    let provider = ScriptedProvider::new(vec![reply("elsewhere")]);
    let mut h = harness(dir.path(), provider).await;
    let main = h.kernel.open_session("main").await.unwrap();
    let mut entries = h.kernel.subscribe(main.id).await.unwrap();
    let said = h
        .kernel
        .submit(main.id, EventId::new(), "hello".into(), Vec::new());
    said.await.unwrap();
    finish(&mut entries).await;
    let channel = start(&h.deps, &h.adapter).await;
    receive(&mut h.polling).await;
    command(&mut h, update(1, Action::Compact)).await;
    assert!(context(&h).await.compaction_requested);
    channel.shutdown().await.unwrap();
    h.kernel.shutdown().await.unwrap();
}

#[tokio::test]
async fn compact_during_a_run_waits_for_the_next_run_without_interrupting_work() {
    let dir = tempfile::tempdir().unwrap();
    let gate = super::Gate::new("main");
    let provider = ScriptedProvider::new(vec![
        reply("current answer"),
        reply("summary"),
        reply("next answer"),
    ]);
    let composer = Arc::new(RequestedComposer::default());
    let mut h = harness_with(
        dir.path(),
        provider.clone(),
        configuration(),
        composer.clone(),
        |deps| deps.memories = gate.clone(),
    )
    .await;
    let channel = start(&h.deps, &h.adapter).await;
    receive(&mut h.polling).await;
    h.updates
        .send(vec![update(1, Action::Message("current work".into()))])
        .await
        .unwrap();
    receive(&mut h.polling).await;
    gate.entered.notified().await;
    command(&mut h, update(2, Action::Compact)).await;
    assert!(context(&h).await.compaction_requested);
    assert!(provider.requests.lock().unwrap().is_empty());
    gate.release.notify_one();
    let answer = receive(&mut h.sending).await;
    assert_eq!(answer.text, "current answer");
    answer.result.send(Ok(())).unwrap();
    command(&mut h, update(3, Action::Message("next work".into()))).await;
    channel.shutdown().await.unwrap();
    {
        let inputs = composer.0.lock().unwrap();
        assert!(!inputs[0].compaction_requested);
        assert_eq!(
            inputs
                .iter()
                .filter(|input| input.compaction_requested)
                .count(),
            1
        );
    }
    h.kernel.shutdown().await.unwrap();
}

#[tokio::test]
async fn clear_stops_the_run_at_a_boundary_and_supersedes_unanswered_inputs() {
    let dir = tempfile::tempdir().unwrap();
    let gate = super::Gate::new("main");
    let provider = ScriptedProvider::new(vec![reply("fresh answer")]);
    let mut h = harness_with(
        dir.path(),
        provider.clone(),
        configuration(),
        Arc::new(TestComposer),
        |deps| deps.memories = gate.clone(),
    )
    .await;
    let channel = start(&h.deps, &h.adapter).await;
    receive(&mut h.polling).await;
    h.updates
        .send(vec![update(1, Action::Message("old work".into()))])
        .await
        .unwrap();
    receive(&mut h.polling).await;
    gate.entered.notified().await;
    h.updates
        .send(vec![
            update(2, Action::Message("pending input".into())),
            update(3, Action::Clear),
        ])
        .await
        .unwrap();
    receive(&mut h.polling).await;
    // What came of the Run, and the receipt of the clear.
    for _ in 0..2 {
        receive(&mut h.sending).await.result.send(Ok(())).unwrap();
    }
    let main = h.kernel.open_session("main").await.unwrap();
    let log = h.kernel.log(main.id, None).await.unwrap();
    let ends = log.iter().filter_map(|entry| match &entry.body {
        EntryBody::RunEnded { end, .. } => Some(end),
        _ => None,
    });
    assert_eq!(ends.collect::<Vec<_>>(), [&RunEnd::Backtracked]);
    command(&mut h, update(4, Action::Message("fresh input".into()))).await;
    channel.shutdown().await.unwrap();
    {
        let requests = provider.requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        let text = requests[0]
            .messages
            .iter()
            .map(Message::joined_text)
            .collect::<Vec<_>>()
            .join("\n");
        assert!(!text.contains("old work") && !text.contains("pending input"));
        assert!(text.contains("fresh input"));
    }
    h.kernel.shutdown().await.unwrap();
}

#[tokio::test]
async fn a_message_that_needs_a_new_root_gets_a_receipt_when_the_control_plane_is_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(dir.path(), ScriptedProvider::new(vec![])).await;
    let db = rusqlite::Connection::open(store_paths(dir.path()).db).unwrap();
    db.execute_batch("CREATE TRIGGER fail_root BEFORE INSERT ON root_directory BEGIN SELECT RAISE(FAIL, 'root directory unavailable'); END;").unwrap();
    let channel = start(&h.deps, &h.adapter).await;
    receive(&mut h.polling).await;
    // Applying the command fails, which stops the replica: it takes no command any more.
    assert!(h.kernel.open_session("main").await.is_err());
    // A message whose conversation has no Session needs a new root, which the control plane
    // does not give now: the owner is answered with a receipt. The connection does not stop for it:
    // a further message is answered the same way.
    let messages = [(1, "hello"), (2, "again")];
    let messages = messages.map(|(offset, text)| update(offset, Action::Message(text.into())));
    h.updates.send(messages.into()).await.unwrap();
    let mut receipts = Vec::new();
    for _ in 0..2 {
        let sent = receive(&mut h.sending).await;
        receipts.push(sent.text);
        sent.result.send(Ok(())).unwrap();
    }
    assert_eq!(receipts[0], receipts[1]);
    // Nothing waits for any Session.
    assert!(h.kernel.sessions().await.unwrap().is_empty());
    let waiting: u32 = db
        .query_row("SELECT COUNT(*) FROM inbox", [], |row| row.get(0))
        .unwrap();
    assert_eq!(waiting, 0);
    channel.shutdown().await.unwrap();
    db.execute_batch("DROP TRIGGER fail_root;").unwrap();
    h.kernel.shutdown().await.unwrap();
}

/// The protocol said that the conversation was no more, and the owner writes a command there. It
/// goes to `main` as a message would.
#[tokio::test]
async fn a_conversation_that_is_back_goes_to_main_for_commands_too() {
    let dir = tempfile::tempdir().unwrap();
    let provider = ScriptedProvider::new(["first", "second"].map(reply).into());
    let mut h = harness(dir.path(), provider).await;
    let channel = start(&h.deps, &h.adapter).await;
    receive(&mut h.polling).await;
    let message = |offset| update(offset, Action::Message("hello".into()));
    let (_, first) = command(&mut h, message(1)).await;
    h.updates.send(vec![message(2)]).await.unwrap();
    receive(&mut h.polling).await;
    let second = receive(&mut h.sending).await;
    second.result.send(Err(outgoing::gone())).unwrap();
    children::state_where(&h, |state| state["routes"] == json!({})).await;
    let main = h.kernel.open_session("main").await.unwrap();
    let mut entries = h.kernel.subscribe(main.id).await.unwrap();
    let mut back = update(3, Action::Backtrack);
    back.input.reply_to = Some(first);
    command(&mut h, back).await;
    backtracked(&mut entries).await;
    channel.shutdown().await.unwrap();
    h.kernel.shutdown().await.unwrap();
}
