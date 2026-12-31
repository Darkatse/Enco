//! A channel is open on one node, and the Session its conversation goes to may be on another.
use super::conversation::command;
use super::*;
use crate::support::{sides, space};
use enco_host::link::Apart;
use std::collections::BTreeSet;

/// A Session another node holds has no model and no Run to show here. `/status` says where it is,
/// and how far this node's copy goes only while no more of it can arrive.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_status_of_a_session_elsewhere_says_where_it_is() {
    let idle = || ScriptedProvider::new(vec![]);
    let (mesh, first, second) = space::two_nodes(idle(), idle()).await;
    second.kernel.open_session("main").await.unwrap();
    first.follows(&second).await;
    let [here, there] = [&first, &second].map(|node| node.store.member().node);
    let mut h = controlled(channel_deps(&first.kernel, &first.store, &first.background));
    let channel = start(&h.deps, &h.adapter).await;
    receive(&mut h.polling).await;
    let (text, _) = command(&mut h, update(1, Action::Status)).await;
    let lines: Vec<_> = text.lines().take(4).collect();
    assert_eq!(
        lines,
        [
            "**`main`** · profile `default`",
            "",
            "- **State:** on `second`",
            "- **Context:** no requests in this conversation yet"
        ]
    );
    mesh.part(here, there, Apart::Dialing { failed: None });
    let (text, _) = command(&mut h, update(2, Action::Status)).await;
    assert_eq!(
        text.lines().nth(2).unwrap(),
        "- **State:** on `second`, not connected; nothing of it is here yet"
    );
    channel.shutdown().await.unwrap();
    h.kernel.shutdown().await.unwrap();
    second.stop().await;
}

/// A message for a Session elsewhere is answered in the conversation it came from, and its receipt
/// says nothing of nodes while the two are connected. Once they are not, the owner is told where
/// the message waits, and gets the answer when they are connected again.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_message_for_a_session_elsewhere_is_answered_here_or_said_to_wait() {
    let idle = ScriptedProvider::new(vec![]);
    let answering = ScriptedProvider::new(vec![reply("one"), reply("two")]);
    let (mesh, first, second) = space::two_nodes(idle, answering).await;
    second.kernel.open_session("main").await.unwrap();
    first.follows(&second).await;
    let [here, there] = [&first, &second].map(|node| node.store.member().node);
    let mut h = controlled(channel_deps(&first.kernel, &first.store, &first.background));
    let channel = start(&h.deps, &h.adapter).await;
    receive(&mut h.polling).await;
    let message = |offset, text: &str| update(offset, Action::Message(text.into()));
    let (text, _) = command(&mut h, message(1, "first question")).await;
    assert_eq!(text, "one");
    let (text, _) = command(&mut h, update(2, Action::Halt(None))).await;
    assert_eq!(
        text,
        "`main` is on `second`, which halts it and its children."
    );

    for (from, to) in [(here, there), (there, here)] {
        mesh.part(from, to, Apart::Dialing { failed: None });
    }
    let waits = "`main` is on `second`, which is not connected now. This waits here and goes to `second` once it is.";
    let (text, _) = command(&mut h, message(3, "second question")).await;
    assert_eq!(text, waits);
    let (text, _) = command(&mut h, update(4, Action::Compact)).await;
    assert_eq!(
        text,
        format!("The conversation will be compacted when the next Run starts.\n\n{waits}")
    );
    for (from, to) in [(here, there), (there, here)] {
        mesh.mend(from, to);
    }
    let sent = receive(&mut h.sending).await;
    assert_eq!(sent.text, "two");
    sent.result.send(Ok(())).unwrap();
    channel.shutdown().await.unwrap();
    h.kernel.shutdown().await.unwrap();
    second.stop().await;
}

/// The conversations that the replies of `session` went to, in order, by its Log on `side`.
async fn replied_in(side: &sides::Side, session: SessionId) -> Vec<String> {
    let mut conversations = Vec::new();
    for entry in side.log(session).await {
        let end = RoundEnd::Replied;
        if !matches!(&entry.body, EntryBody::RoundEnded { end: how, .. } if *how == end) {
            continue;
        }
        let to = side.node.kernel.reply_destination(session, entry.pos);
        if let Some(ReplyDestination::Channel { conversation, .. }) = to.await.unwrap() {
            conversations.push(conversation);
        }
    }
    conversations
}

/// A Session is taken over while the node it was on, which has the channel, works on: it had
/// started a Run and created a child there. Once that node hears of the takeover, what the channel
/// shows of the two goes away, and what the Session says from then on is answered where the owner
/// wrote last as far as both nodes know. Both conversations are served as before.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_channel_goes_on_where_a_session_was_taken_from() {
    let (mesh, mut first, second) = sides::two_nodes().await;
    let main = second.open("main").await;
    first.node.follows(&second.node).await;
    let nodes = [&first, &second].map(|side| side.node.store.member().node);
    let sides::Side {
        node, mut prompts, ..
    } = second;
    let mut h = controlled(channel_deps(&node.kernel, &node.store, &node.background));
    let channel = start(&h.deps, &h.adapter).await;
    receive(&mut h.polling).await;
    let message = |offset, text: &str| update(offset, Action::Message(text.into()));
    h.updates
        .send(vec![message(1, "first question")])
        .await
        .unwrap();
    receive(&mut prompts).await.respond(reply("first answer"));
    let sent = receive(&mut h.sending).await;
    assert_eq!(sent.text, "first answer");
    sent.result.send(Ok(())).unwrap();
    // It reads on only as it knows that the message is not with it alone, which it would not learn
    // while the nodes are apart.
    receive(&mut h.polling).await;
    let ended = |body: &EntryBody| matches!(body, EntryBody::RunEnded { .. });
    first.until_logged(main.id, ended).await;

    sides::apart(&mesh, nodes);
    h.adapter.activity_enabled.store(true, Ordering::SeqCst);
    let conversations = &h.adapter.conversations_enabled;
    conversations.store(true, Ordering::SeqCst);
    // Each card is named after the conversation it is in, and is there until it is taken away.
    let (created, mut cards) = mpsc::unbounded_channel();
    let (removed, mut away) = mpsc::unbounded_channel();
    let answering = tokio::spawn(async move {
        while let Some(card) = h.activity.recv().await {
            if card.shown.is_none() {
                created.send(card.target.clone()).unwrap();
            }
            if matches!(card.update, ChannelActivityUpdate::Remove) {
                removed.send(card.target.clone()).unwrap();
            }
            card.result.send(Ok(Some(card.target))).unwrap();
        }
    });
    let mut elsewhere = message(2, "work on it");
    elsewhere.input.conversation = "another chat".into();
    h.updates.send(vec![elsewhere]).await.unwrap();
    let delegated = calls(vec![sides::send("research", "look into it")]);
    receive(&mut prompts).await.respond(delegated);
    let _working = [receive(&mut prompts).await, receive(&mut prompts).await];
    let opened = receive(&mut h.opening).await;
    opened.result.send(Ok(Some("child-topic".into()))).unwrap();
    assert_eq!(receive(&mut cards).await, "another chat");
    assert_eq!(receive(&mut cards).await, "child-topic");

    first.take_over("main").await;
    let [here, there] = nodes;
    mesh.mend(here, there);
    mesh.mend(there, here);
    let gone = BTreeSet::from([receive(&mut away).await, receive(&mut away).await]);
    assert_eq!(
        gone,
        ["another chat", "child-topic"].map(String::from).into()
    );
    let closed = receive(&mut h.closing).await;
    assert_eq!(closed.target, "child-topic");
    closed.result.send(Ok(())).unwrap();
    first
        .asked("You ran `session_send`")
        .await
        .respond(reply("noted"));
    let sent = receive(&mut h.sending).await;
    assert_eq!((&*sent.target, &*sent.text), ("chat", "noted"));
    sent.result.send(Ok(())).unwrap();
    for (offset, conversation) in [(3, "another chat"), (4, "child-topic")] {
        let mut asked = message(offset, "are you there");
        asked.input.conversation = conversation.into();
        h.updates.send(vec![asked]).await.unwrap();
        first.asked("are you there").await.respond(reply("here"));
        let sent = receive(&mut h.sending).await;
        assert_eq!((&*sent.target, &*sent.text), (conversation, "here"));
        sent.result.send(Ok(())).unwrap();
    }
    // Each reply went where the owner had written last by then, and not where they wrote after it.
    let went = replied_in(&first, main.id).await;
    assert_eq!(went, ["chat", "chat", "another chat", "child-topic"]);
    while cards.try_recv().is_ok() {
        receive(&mut away).await;
    }
    channel.shutdown().await.unwrap();
    h.kernel.shutdown().await.unwrap();
    answering.abort();
    first.node.stop().await;
}

/// The owner has the node that a channel is on take a root over. What cannot be done is only said,
/// and the channel goes on: a child goes where its root goes, and a root can come by itself from a
/// node that is connected. Once that node is out of reach the root is listed, a group chat refuses,
/// and what waited for the root is answered here after the owner named it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_owner_takes_a_session_over_from_a_conversation() {
    let (mesh, first, mut second) = sides::two_nodes().await;
    let main = second.open("main").await;
    first.node.follows(&second.node).await;
    second.say(main.id, "work on it").await;
    let delegated = calls(vec![sides::send("research", "look into it")]);
    second.asked("work on it").await.respond(delegated);
    second.asked("work on it").await.respond(reply("waiting"));
    let found = second.asked("look into it").await;
    found.respond(reply("found it"));
    second.asked("found it").await.respond(reply("done"));
    let idle = |state: &enco_kernel::ActorState| *state == enco_kernel::ActorState::Idle;
    second.until(main.id, idle).await;
    space::followed(&first.node, &second.node).await;
    let nodes = [&first, &second].map(|side| side.node.store.member().node);
    let sides::Side {
        node, mut prompts, ..
    } = first;
    let mut h = controlled(channel_deps(&node.kernel, &node.store, &node.background));
    let channel = start(&h.deps, &h.adapter).await;
    receive(&mut h.polling).await;
    let take_over = |offset, name: Option<&str>| {
        let action = Action::Takeover(name.map(String::from));
        update(offset, action)
    };
    for (offset, name, told) in [
        (
            1,
            Some("main/research"),
            "`main/research` goes where `main` goes: take over `main` instead",
        ),
        (
            2,
            Some("main"),
            "`main` is on `second`, which is connected. Have it come here itself: run `enco roam main first`. If it cannot, stop Enco on `second` first.",
        ),
        (
            3,
            None,
            "There is no Session to take over: each is here, on `first`, or on a node that it can come from by itself.",
        ),
    ] {
        let (text, _) = command(&mut h, take_over(offset, name)).await;
        assert_eq!(text, told);
    }

    sides::apart(&mesh, nodes);
    let asked = update(4, Action::Message("are you there".into()));
    let (text, _) = command(&mut h, asked).await;
    assert!(text.contains("This waits here"), "{text}");
    let (text, _) = command(&mut h, take_over(5, None)).await;
    let lines: Vec<_> = text.lines().collect();
    let [_, "", second_is, main_there, "", how] = lines[..] else {
        panic!("{text}")
    };
    assert!(second_is.starts_with("On `second`, "), "{text}");
    let ends = "- `main`: the copy here ends at ";
    assert!(main_there.starts_with(ends), "{text}");
    let now = "To have one go on here, on `first`, send `/takeover <name>`. ";
    assert!(how.starts_with(now), "{text}");
    let mut in_a_group = take_over(6, Some("main"));
    in_a_group.input.direct = false;
    let (text, _) = command(&mut h, in_a_group).await;
    assert!(
        text.ends_with("in a conversation private to you."),
        "{text}"
    );
    let there = h.store.elsewhere(main.id).await.unwrap();
    assert!(there.is_some());

    let (text, _) = command(&mut h, take_over(7, Some("main"))).await;
    let now_here = "`main` is on `first` now, and goes on from ";
    assert!(text.starts_with(now_here), "{text}");
    receive(&mut prompts).await.respond(reply("here"));
    let sent = receive(&mut h.sending).await;
    assert_eq!((&*sent.target, &*sent.text), ("chat", "here"));
    sent.result.send(Ok(())).unwrap();
    channel.shutdown().await.unwrap();
    h.kernel.shutdown().await.unwrap();
    second.node.stop().await;
}
