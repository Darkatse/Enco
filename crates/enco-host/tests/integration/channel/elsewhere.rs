//! A channel is open on one node, and the Session its conversation goes to may be on another.
use super::conversation::command;
use super::*;
use crate::support::{sides, space};
use enco_host::link::Apart;
use std::collections::BTreeSet;

/// A message for a Session elsewhere is answered in the conversation it came from. `/status` and a
/// halt say where the Session is. Once the two nodes are not connected, the owner is told where
/// what they send waits, and gets the answer when they are connected again.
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
    for (offset, action) in [(2, Action::Status), (3, Action::Halt(None))] {
        let (text, _) = command(&mut h, update(offset, action)).await;
        assert!(text.contains("`second`"), "{text}");
    }

    for (from, to) in [(here, there), (there, here)] {
        mesh.part(from, to, Apart::Dialing { failed: None });
    }
    for waits in [message(4, "second question"), update(5, Action::Compact)] {
        let (text, _) = command(&mut h, waits).await;
        assert!(text.contains("`second`"), "{text}");
    }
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
    first.asked("`session_send`").await.respond(reply("noted"));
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
    let (text, _) = command(&mut h, take_over(1, Some("main/research"))).await;
    assert!(text.contains("`main`"), "{text}");
    let (text, _) = command(&mut h, take_over(2, Some("main"))).await;
    assert!(text.contains("`enco roam main first`"), "{text}");
    let (text, _) = command(&mut h, take_over(3, None)).await;
    assert!(!text.contains("`main`"), "{text}");

    sides::apart(&mesh, nodes);
    let asked = update(4, Action::Message("are you there".into()));
    command(&mut h, asked).await;
    let (text, _) = command(&mut h, take_over(5, None)).await;
    for fact in ["`main`", "`second`", "`/takeover <name>`"] {
        assert!(text.contains(fact), "{text}");
    }
    let mut in_a_group = take_over(6, Some("main"));
    in_a_group.input.direct = false;
    command(&mut h, in_a_group).await;
    let there = h.store.elsewhere(main.id).await.unwrap();
    assert!(there.is_some());

    command(&mut h, take_over(7, Some("main"))).await;
    receive(&mut prompts).await.respond(reply("here"));
    let sent = receive(&mut h.sending).await;
    assert_eq!((&*sent.target, &*sent.text), ("chat", "here"));
    sent.result.send(Ok(())).unwrap();
    channel.shutdown().await.unwrap();
    h.kernel.shutdown().await.unwrap();
    second.node.stop().await;
}
