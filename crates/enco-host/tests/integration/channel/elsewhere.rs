//! A channel is open on one node, and the Session its conversation goes to may be on another.
use super::conversation::command;
use super::*;
use crate::support::space;
use enco_host::link::Apart;

/// A Session another node holds has no model and no Run to show here. `/status` says where it is,
/// and how far this node's copy goes only while no more of it can arrive.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_status_of_a_session_elsewhere_says_where_it_is() {
    let idle = || ScriptedProvider::new(vec![]);
    let (mesh, first, second) = space::two_nodes(idle(), idle()).await;
    second.kernel.open_session("main").await.unwrap();
    first.follows(&second).await;
    let [here, there] = [&first, &second].map(|node| node.store.member().node);
    let mut h = controlled(first.kernel, Arc::clone(&first.store));
    let channel = start(&h.kernel, &h.store, &h.adapter);
    receive(&mut h.polling).await;
    let (text, _) = command(&mut h, update(1, Action::Status)).await;
    let lines: Vec<_> = text.lines().take(2).collect();
    assert_eq!(
        lines,
        [
            "main · profile default · on `second`",
            "Context: no requests in this conversation yet"
        ]
    );
    mesh.part(here, there, Apart::Dialing { failed: None });
    let (text, _) = command(&mut h, update(2, Action::Status)).await;
    assert_eq!(
        text.lines().next().unwrap(),
        "main · profile default · on `second`, not connected; nothing of it is here yet"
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
    let mut h = controlled(first.kernel, Arc::clone(&first.store));
    let channel = start(&h.kernel, &h.store, &h.adapter);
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
        format!("The conversation will be compacted when the next Run starts.\n{waits}")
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
