//! A node accepts an input for any Session, and hands it to the node that holds the Session. Nodes
//! over a mesh, with a kernel each: the second holds every tree and does the work.
#![expect(clippy::unwrap_used, reason = "test helpers fail by panicking")]
use crate::support::{
    space,
    space::{Node, followed, mend, part},
    *,
};
use enco_core::*;
use enco_host::{
    link::MESSAGE_MAX_BYTES,
    status::{AttentionKind, OwnerAction, Step},
};
use enco_kernel::*;

/// Two nodes, of which the second answers with `steps`.
async fn two_nodes(steps: Vec<Result<Completion, Failure>>) -> (Mesh, Node, Node) {
    let idle = ScriptedProvider::new(vec![]);
    space::two_nodes(idle, ScriptedProvider::new(steps)).await
}

/// Have the owner say `text` to `session` on `node`.
async fn say(node: &Node, session: SessionId, text: &str, attachments: Vec<Attachment>) {
    let said = node
        .kernel
        .submit(session, EventId::new(), text.into(), attachments);
    assert_eq!(said.await.unwrap(), Accepted::New);
}

/// Wait until `held` holds of what `node` tells of its inputs for the tree of `session`.
async fn until(node: &Node, session: SessionId, held: impl Fn(&Option<HeldUp>) -> bool) {
    let reached = async {
        while !held(
            &node
                .store
                .elsewhere(session)
                .await
                .unwrap()
                .unwrap()
                .held_up,
        ) {
            tokio::task::yield_now().await;
        }
    };
    tokio::time::timeout(space::PATIENCE, reached)
        .await
        .unwrap();
}

/// Wait until no input for `session` waits on `node`.
async fn until_none_waits(node: &Node, session: SessionId) {
    let reached = async {
        while !node.store.pending(session).await.unwrap().is_empty() {
            tokio::task::yield_now().await;
        }
    };
    tokio::time::timeout(space::PATIENCE, reached)
        .await
        .unwrap();
}

/// The inputs a Log records as consumed, in order.
fn consumed(entries: &[Entry]) -> Vec<&Event> {
    let bodies = entries.iter().map(|entry| &entry.body);
    bodies.filter_map(EntryBody::consumed).collect()
}

/// The steps the owner's status on `node` lists for inputs that wait there.
async fn steps_for_waiting_inputs(node: &Node) -> Vec<Vec<Step>> {
    let page = node.status().await;
    let attention = page.attention().into_iter();
    attention
        .filter(|item| matches!(item.kind, AttentionKind::InputsHeldUp { .. }))
        .map(|item| item.next.first)
        .collect()
}

/// What the owner says and asks on one node is done where the Session is: the message arrives with
/// its file, which may take more than one message between the nodes, a working directory is one of
/// that node, and the reply is read where the owner is. Nothing waits on either node after that.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_input_is_answered_where_its_session_is() {
    let (_mesh, first, second) = two_nodes(vec![reply("read it")]).await;
    let main = second.kernel.open_session("main").await.unwrap();
    first.follows(&second).await;
    let large = vec![7; MESSAGE_MAX_BYTES + 1000];
    let file = first.kernel.store_attachment("large.bin".into(), &large);
    let file = file.await.unwrap();
    let mut here = first.kernel.subscribe(main.id).await.unwrap();

    let directory = first.kernel.set_working_dir(main.id, "/there".into());
    let directory = directory.await.unwrap();
    assert_eq!(directory.node, second.store.member().node);
    // It is in effect here at once, as an accepted command is on the node that holds the Session.
    let effective = first.store.session(main.id).await.unwrap().unwrap();
    assert_eq!(effective.working_dir, directory);
    say(&first, main.id, "read this", vec![file.clone()]).await;

    let answered = finish(&mut here).await;
    assert!(matches!(
        answered.last().unwrap().body,
        EntryBody::RunEnded {
            end: RunEnd::Completed,
            ..
        }
    ));
    let held = second.store.held_blob(&file.content()).await.unwrap();
    assert_eq!(held, Some(large));
    let committed = second.store.committed_session(main.id).await.unwrap();
    assert_eq!(committed.unwrap().working_dir, directory);
    for node in [&first, &second] {
        assert_eq!(node.store.pending(main.id).await.unwrap(), []);
    }
    second.stop().await;
    first.stop().await;
}

/// Inputs accepted while the holder is out of reach wait, also over a restart, and the status says
/// so. The holder gets them together, in the order they were accepted and once it has every file they
/// name. So it does nothing that a halt among them superseded: only the last is answered.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn inputs_wait_for_their_holder_which_starts_none_that_a_halt_superseded() {
    let (mesh, first, second) = two_nodes(vec![reply("two")]).await;
    let main = second.kernel.open_session("main").await.unwrap();
    first.follows(&second).await;
    part(&mesh, &first, &second);
    let note = first.kernel.store_attachment("note.txt".into(), b"note");
    let note = note.await.unwrap();
    say(&first, main.id, "one", Vec::new()).await;
    say(&first, main.id, "read this", vec![note]).await;
    let halted = first.kernel.halt(main.id).await.unwrap();
    assert!(matches!(halted, Place::Elsewhere(place) if place.holder.name.as_str() == "second"));
    say(&first, main.id, "two", Vec::new()).await;
    let waiting = first.store.pending(main.id).await.unwrap();

    let home = first.stop().await;
    let first = space::start(&mesh, home, ScriptedProvider::new(vec![])).await;
    let four = Some(HeldUp {
        inputs: 4,
        cause: HeldUpCause::NotConnected,
    });
    until(&first, main.id, |held_up| *held_up == four).await;
    let reconnect = Step::AskOwner(OwnerAction::Reconnect {
        node: second.store.member().name.clone(),
    });
    assert_eq!(
        steps_for_waiting_inputs(&first).await,
        [vec![reconnect.clone()]]
    );

    let mut here = first.kernel.subscribe(main.id).await.unwrap();
    let asked_for_the_file =
        mesh.pause_request(second.store.member().node, first.store.member().node);
    mend(&mesh, &first, &second);
    asked_for_the_file.reached.notified().await;
    assert_eq!(second.store.pending(main.id).await.unwrap(), []);
    assert_eq!(second.store.log(main.id, None).await.unwrap(), []);
    asked_for_the_file.resume.notify_one();
    let entries = finish(&mut here).await;
    assert!(consumed(&entries).into_iter().eq(&waiting));
    let runs = entries.iter();
    let runs = runs.filter(|entry| matches!(entry.body, EntryBody::RunStarted { .. }));
    assert_eq!(runs.count(), 1);
    until(&first, main.id, Option::is_none).await;
    assert!(steps_for_waiting_inputs(&first).await.is_empty());
    second.stop().await;
    first.stop().await;
}

/// A tree whose inputs take long to hand over, for a file they name, keeps no other tree waiting,
/// though the input for that one is accepted only after the first were on their way. One accepted
/// meanwhile for the same tree goes there next.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn inputs_on_their_way_keep_no_other_tree_waiting() {
    let (mesh, first, second) = two_nodes((0..3).map(|_| reply("done")).collect()).await;
    let main = second.kernel.open_session("main").await.unwrap();
    let work = second.kernel.open_session("work").await.unwrap();
    first.follows(&second).await;
    let note = first.kernel.store_attachment("note.txt".into(), b"note");
    let note = note.await.unwrap();
    let asked_for_the_file =
        mesh.pause_request(second.store.member().node, first.store.member().node);
    say(&first, main.id, "read this", vec![note]).await;
    asked_for_the_file.reached.notified().await;
    say(&first, main.id, "and this", Vec::new()).await;

    let mut here = first.kernel.subscribe(work.id).await.unwrap();
    say(&first, work.id, "hello", Vec::new()).await;
    finish(&mut here).await;
    let waiting = first.store.pending(main.id).await.unwrap();
    assert_eq!(waiting.len(), 2);

    asked_for_the_file.resume.notify_one();
    until_none_waits(&first, main.id).await;
    let log = second.store.log(main.id, None).await.unwrap();
    assert!(consumed(&log).into_iter().eq(&waiting));
    second.stop().await;
    first.stop().await;
}

/// The same input accepted on two nodes, as when a client that lost its node sends it again, is
/// consumed once, and waits nowhere then.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_input_accepted_on_two_nodes_is_consumed_once() {
    let (mesh, first, second) = two_nodes(vec![reply("once"), reply("twice")]).await;
    let home = tempfile::tempdir().unwrap();
    space::join(&mesh, &first, home.path(), "third").await;
    let third = space::start(&mesh, home, ScriptedProvider::new(vec![])).await;
    let main = second.kernel.open_session("main").await.unwrap();
    for node in [&first, &third] {
        node.follows(&second).await;
        part(&mesh, node, &second);
    }
    let event = EventId::new();
    for node in [&first, &third] {
        let said = node
            .kernel
            .submit(main.id, event, "hello".into(), Vec::new());
        assert_eq!(said.await.unwrap(), Accepted::New);
    }
    let mut there = second.kernel.subscribe(main.id).await.unwrap();
    for node in [&first, &third] {
        mend(&mesh, node, &second);
    }
    finish(&mut there).await;
    for node in [&first, &third] {
        until_none_waits(node, main.id).await;
        until(node, main.id, Option::is_none).await;
    }
    let log = second.store.log(main.id, None).await.unwrap();
    let ids: Vec<_> = consumed(&log).iter().map(|event| event.id).collect();
    assert_eq!(ids, [event]);
    assert_eq!(second.store.pending(main.id).await.unwrap(), []);
    third.stop().await;
    second.stop().await;
    first.stop().await;
}

/// The node that holds a Session has the last word on an input: one it takes neither now nor later
/// leaves the node that accepted it, and keeps nothing after it waiting.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_input_its_holder_refuses_leaves_the_node_that_accepted_it() {
    let task = serde_json::json!({"to": "research", "text": "look into it", "profile": "default"});
    let delegate = calls(vec![call("session_send", &task.to_string())]);
    let steps = scheduling().into_iter().chain([delegate]);
    let steps = steps.chain((0..6).map(|_| reply("done"))).collect();
    let (mesh, first, second) = two_nodes(steps).await;
    let main = second.kernel.open_session("main").await.unwrap();
    let mut there = second.kernel.subscribe(main.id).await.unwrap();
    let schedule = agent_schedule(&second.kernel, main.id, &mut there).await;
    say(&second, main.id, "delegate", Vec::new()).await;
    finish(&mut there).await;
    let child = second.kernel.find_session("main/research").await.unwrap();
    first.follows(&second).await;
    followed(&first, &second).await;
    // A child is archived where its name was given out.
    let archived = first.kernel.archive("main/research").await.unwrap_err();
    assert_eq!(
        archived.to_string(),
        "session main/research is on second: archive it there"
    );

    part(&mesh, &first, &second);
    for node in [&first, &second] {
        let cancelled = node.kernel.cancel_schedule(schedule).await.unwrap();
        assert_eq!(cancelled, Some(main.id));
    }
    say(&first, child.id, "too late", Vec::new()).await;
    say(&first, main.id, "in time", Vec::new()).await;
    second.kernel.archive("main/research").await.unwrap();
    mend(&mesh, &first, &second);
    for session in [main.id, child.id] {
        until_none_waits(&first, session).await;
    }
    let texts = |entries: &[Entry]| {
        let events = consumed(entries).into_iter();
        let texts = events.filter_map(|event| match &event.body {
            EventBody::UserMessage { text, .. } => Some(text.clone()),
            _ => None,
        });
        texts.collect::<Vec<_>>()
    };
    let log = second.store.log(main.id, None).await.unwrap();
    assert_eq!(texts(&log).last().unwrap(), "in time");
    let log = second.store.log(child.id, None).await.unwrap();
    assert!(texts(&log).is_empty());
    second.stop().await;
    first.stop().await;
}

/// An input whose file the node that accepted it cannot read stays there and the status says why,
/// while those for other trees arrive. It goes on once the file is readable.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_input_its_holder_cannot_take_yet_keeps_no_other_tree_waiting() {
    let (_mesh, first, second) = two_nodes((0..2).map(|_| reply("done")).collect()).await;
    let main = second.kernel.open_session("main").await.unwrap();
    let work = second.kernel.open_session("work").await.unwrap();
    first.follows(&second).await;
    let note = first.kernel.store_attachment("note.txt".into(), b"note");
    let note = note.await.unwrap();
    let kept = first.store.blob_path(&note.content());
    // A directory in the place of a file is there and cannot be read as one.
    let aside = kept.with_extension("aside");
    std::fs::rename(&kept, &aside).unwrap();
    std::fs::create_dir(&kept).unwrap();
    say(&first, main.id, "read this", vec![note]).await;
    let mut here = first.kernel.subscribe(work.id).await.unwrap();
    say(&first, work.id, "hello", Vec::new()).await;
    finish(&mut here).await;
    until(&first, main.id, |held_up| {
        matches!(
            held_up,
            Some(HeldUp { inputs: 1, cause: HeldUpCause::Failed { reason } })
                if reason.starts_with("the content it names could not be read")
        )
    })
    .await;
    assert_eq!(
        steps_for_waiting_inputs(&first).await,
        [vec![Step::AskOwner(OwnerAction::HostFault)]]
    );

    let mut here = first.kernel.subscribe(main.id).await.unwrap();
    std::fs::remove_dir(&kept).unwrap();
    std::fs::rename(&aside, &kept).unwrap();
    finish(&mut here).await;
    second.stop().await;
    first.stop().await;
}
