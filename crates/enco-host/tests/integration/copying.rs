//! Every node keeps a copy of each tree another node holds, and follows it while the two are
//! connected. Two nodes over a mesh, with a kernel each: the second holds every tree and does the
//! work, the first follows.
#![expect(clippy::unwrap_used, reason = "test helpers fail by panicking")]
use crate::support::{space, space::Node, *};
use enco_core::*;
use enco_host::{
    link::{Apart, MESSAGE_MAX_BYTES},
    status::{AttentionKind, OwnerAction, Step},
};
use enco_kernel::*;
use std::collections::BTreeMap;

/// Every Session `node` knows with its Log, which both nodes have alike once the first followed.
async fn known(node: &Node) -> BTreeMap<SessionId, (SessionRecord, Vec<Entry>)> {
    let mut known = BTreeMap::new();
    for KnownSession { session, .. } in node.store.sessions().await.unwrap() {
        let log = node.store.log(session.id, None).await.unwrap();
        known.insert(session.id, (session, log));
    }
    known
}

/// Wait until `copy` knows every Session as `holder` does now.
async fn followed(copy: &Node, holder: &Node) {
    let mut changes = copy.store.log_changes();
    let there = known(holder).await;
    let reached = async {
        while known(copy).await != there {
            changes.next().await;
        }
    };
    tokio::time::timeout(space::PATIENCE, reached)
        .await
        .unwrap();
}

/// Have the owner say `text` to `session` on the node that holds it.
async fn say(holder: &Node, session: SessionId, text: &str, attachments: Vec<Attachment>) {
    let said = holder
        .kernel
        .submit(session, EventId::new(), text.into(), attachments);
    assert_eq!(said.await.unwrap(), Accepted::New);
}

/// Two nodes, of which the second answers with `steps`.
async fn two_nodes(steps: Vec<Result<Completion, Failure>>) -> (Mesh, Node, Node) {
    let idle = ScriptedProvider::new(vec![]);
    space::two_nodes(idle, ScriptedProvider::new(steps)).await
}

/// Part both ways the nodes ask each other.
fn part(mesh: &Mesh, first: &Node, second: &Node) {
    let (a, b) = (first.store.member().node, second.store.member().node);
    mesh.part(a, b, Apart::Dialing { failed: None });
    mesh.part(b, a, Apart::Dialing { failed: None });
}

fn mend(mesh: &Mesh, first: &Node, second: &Node) {
    let (a, b) = (first.store.member().node, second.store.member().node);
    mesh.mend(a, b);
    mesh.mend(b, a);
}

fn delegate() -> Result<Completion, Failure> {
    let task = serde_json::json!({"to": "research", "text": "look into it", "profile": "default"});
    calls(vec![call("session_send", &task.to_string())])
}

/// What a Session does on one node is read on another as it happens: its Run, the child it creates
/// and the exact requests it sent.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_node_follows_what_a_session_elsewhere_does() {
    let steps = std::iter::once(delegate()).chain((0..6).map(|_| reply("done")));
    let (_mesh, first, second) = two_nodes(steps.collect()).await;
    let main = second.kernel.open_session("main").await.unwrap();
    first.follows(&second).await;
    let mut there = second.kernel.subscribe(main.id).await.unwrap();
    let mut here = first.kernel.subscribe(main.id).await.unwrap();
    say(&second, main.id, "hello", Vec::new()).await;
    assert_eq!(finish(&mut here).await, finish(&mut there).await);

    let child = first.kernel.find_session("main/research").await.unwrap();
    assert_eq!(child.parent.as_ref().unwrap().id, main.id);
    let mut child_here = first.kernel.subscribe(child.id).await.unwrap();
    second.kernel.archive("main/research").await.unwrap();
    // Its Log ends here as it does there, and with it the reading.
    let ended = async { while child_here.next().await.unwrap().is_some() {} };
    tokio::time::timeout(space::PATIENCE, ended).await.unwrap();
    followed(&first, &second).await;
    let gone = first.kernel.find_session("main/research").await;
    assert!(matches!(
        gone,
        Err(KernelError::Lookup(SessionLookupError::Archived(archived))) if archived.ids == [child.id]
    ));

    let [here, there] = [&first, &second].map(|node| node.kernel.inspect(main.id, None));
    let (here, there) = (here.await.unwrap(), there.await.unwrap());
    assert_eq!((here.attempt, here.plan), (there.attempt, there.plan));
    let overview = first.kernel.session_overview(main.id).await.unwrap();
    assert!(
        matches!(overview.place, Place::Elsewhere(place) if place.holder.name.as_str() == "second")
    );
    second.stop().await;
    first.stop().await;
}

/// A schedule shows on every node, and only the node that holds its Session gives its reminders.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn only_the_node_that_holds_a_session_reminds_it() {
    let (_mesh, first, second) = two_nodes(scheduling().into()).await;
    let main = second.kernel.open_session("main").await.unwrap();
    first.follows(&second).await;
    let mut there = second.kernel.subscribe(main.id).await.unwrap();
    let schedule = agent_schedule(&second.kernel, main.id, &mut there).await;
    followed(&first, &second).await;
    for (node, held) in [(&first, &[][..]), (&second, &[schedule][..])] {
        let listed = node.kernel.schedules(None).await.unwrap().into_iter();
        assert!(listed.map(|listed| listed.schedule.id).eq([schedule]));
        let reminding = node.store.held_schedules().await.unwrap().into_iter();
        assert!(
            reminding
                .map(|schedule| schedule.id)
                .eq(held.iter().copied())
        );
    }
    second.stop().await;
    first.stop().await;
}

/// While the two are apart the copy stays as it was and says how far it goes. It goes on from
/// there once they are connected, also when its node stopped meanwhile.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_copy_goes_on_from_where_it_ended() {
    let (mesh, first, second) = two_nodes((0..3).map(|_| reply("done")).collect()).await;
    let main = second.kernel.open_session("main").await.unwrap();
    let mut there = second.kernel.subscribe(main.id).await.unwrap();
    first.follows(&second).await;
    let place = first.store.elsewhere(main.id).await.unwrap().unwrap();
    assert_eq!(place.copy.until, None);
    say(&second, main.id, "one", Vec::new()).await;
    finish(&mut there).await;
    followed(&first, &second).await;

    part(&mesh, &first, &second);
    let copied = first.store.log(main.id, None).await.unwrap();
    say(&second, main.id, "two", Vec::new()).await;
    finish(&mut there).await;
    let place = first.store.elsewhere(main.id).await.unwrap().unwrap();
    assert_eq!(place.copy.until, Some(copied.last().unwrap().at));
    assert_eq!(place.copy.stopped, None);
    // What is apart needs no attention: a laptop is, whenever it is closed.
    let page = first.status().await;
    let copies = |kind: &AttentionKind<'_>| matches!(kind, AttentionKind::CopyStopped { .. });
    assert!(!page.attention().iter().any(|item| copies(&item.kind)));

    let home = first.stop().await;
    let first = space::start(&mesh, home, ScriptedProvider::new(vec![])).await;
    assert_eq!(first.store.log(main.id, None).await.unwrap(), copied);
    mend(&mesh, &first, &second);
    followed(&first, &second).await;
    say(&second, main.id, "three", Vec::new()).await;
    finish(&mut there).await;
    followed(&first, &second).await;
    second.stop().await;
    first.stop().await;
}

/// The archive of a root reaches a node before a child created earlier does: the child is archived
/// here as it is where the tree is held, and the tree is followed until every Log has ended.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_archived_tree_is_followed_until_every_log_has_ended() {
    let steps = std::iter::once(delegate()).chain((0..6).map(|_| reply("done")));
    let (mesh, first, second) = two_nodes(steps.collect()).await;
    let main = second.kernel.open_session("main").await.unwrap();
    first.follows(&second).await;
    part(&mesh, &first, &second);
    let mut there = second.kernel.subscribe(main.id).await.unwrap();
    say(&second, main.id, "hello", Vec::new()).await;
    finish(&mut there).await;
    second.kernel.find_session("main/research").await.unwrap();
    first.kernel.archive("main").await.unwrap();
    // The name is free at once, though the rest of the first tree has yet to come.
    let again = first.kernel.open_session("main").await.unwrap();
    assert_ne!(again.id, main.id);

    mend(&mesh, &first, &second);
    let ended = async { while there.next().await.unwrap().is_some() {} };
    tokio::time::timeout(space::PATIENCE, ended).await.unwrap();
    second.follows(&first).await;
    let mut changes = first.store.log_changes();
    let ended = async {
        loop {
            let mut known = known(&first).await;
            known.remove(&again.id);
            if known.len() == 2 && known.values().all(|(session, _)| session.log_ended) {
                return known;
            }
            changes.next().await;
        }
    };
    let here = tokio::time::timeout(space::PATIENCE, ended).await.unwrap();
    assert!(
        here.values()
            .all(|(session, _)| session.archived_at.is_some())
    );
    let mut there = known(&second).await;
    there.remove(&again.id);
    assert_eq!(here, there);
    second.stop().await;
    first.stop().await;
}

/// A commit is taken once the content it names is here, which may take more than one message.
/// Content its holder lost is not waited for.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_commit_brings_the_content_it_names_that_its_holder_has() {
    let (mesh, first, second) = two_nodes(vec![reply("read them")]).await;
    let main = second.kernel.open_session("main").await.unwrap();
    first.follows(&second).await;
    part(&mesh, &first, &second);
    let large: Vec<u8> = (0..MESSAGE_MAX_BYTES + 1000)
        .map(|index| (index % 251) as u8)
        .collect();
    let mut attachments = Vec::new();
    for (name, bytes) in [("large.bin", &large[..]), ("lost.bin", b"lost")] {
        let stored = second.kernel.store_attachment(name.into(), bytes).await;
        attachments.push(stored.unwrap());
    }
    let [large_at, lost_at] = [0, 1].map(|index: usize| attachments[index].content());
    let mut there = second.kernel.subscribe(main.id).await.unwrap();
    say(&second, main.id, "read these", attachments).await;
    finish(&mut there).await;
    std::fs::remove_file(second.store.blob_path(&lost_at)).unwrap();

    let mut here = first.kernel.subscribe(main.id).await.unwrap();
    mend(&mesh, &first, &second);
    let first_entry = tokio::time::timeout(space::PATIENCE, here.next()).await;
    assert!(first_entry.unwrap().unwrap().is_some());
    assert_eq!(first.store.held_blob(&large_at).await.unwrap(), Some(large));
    assert_eq!(first.store.held_blob(&lost_at).await.unwrap(), None);
    followed(&first, &second).await;
    second.stop().await;
    first.stop().await;
}

/// Content its holder has and cannot read stops the copy of that tree alone, which says why.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn content_a_holder_cannot_read_stops_only_the_copy_that_needs_it() {
    let (mesh, first, second) = two_nodes((0..2).map(|_| reply("done")).collect()).await;
    let main = second.kernel.open_session("main").await.unwrap();
    let work = second.kernel.open_session("work").await.unwrap();
    first.follows(&second).await;
    part(&mesh, &first, &second);
    let note = second.kernel.store_attachment("note.txt".into(), b"note");
    let note = note.await.unwrap();
    let kept = second.store.blob_path(&note.content());
    for (session, attachments) in [(&main, vec![note]), (&work, Vec::new())] {
        let mut there = second.kernel.subscribe(session.id).await.unwrap();
        say(&second, session.id, "hello", attachments).await;
        finish(&mut there).await;
    }
    // A directory in the place of a file is there and cannot be read as one.
    let aside = kept.with_extension("aside");
    std::fs::rename(&kept, &aside).unwrap();
    std::fs::create_dir(&kept).unwrap();

    let mut changes = first.store.log_changes();
    let there = second.store.log(work.id, None).await.unwrap();
    mend(&mesh, &first, &second);
    let reached = async {
        while first.store.log(work.id, None).await.unwrap() != there {
            changes.next().await;
        }
    };
    tokio::time::timeout(space::PATIENCE, reached)
        .await
        .unwrap();
    let copy = async |id| first.store.elsewhere(id).await.unwrap().unwrap().copy;
    let reason = copy(main.id).await.stopped.unwrap();
    assert!(
        reason.starts_with("its holder could not give what comes next"),
        "{reason}"
    );
    assert_eq!(copy(work.id).await.stopped, None);

    std::fs::remove_dir(&kept).unwrap();
    std::fs::rename(&aside, &kept).unwrap();
    let home = first.stop().await;
    let first = space::start(&mesh, home, ScriptedProvider::new(vec![])).await;
    followed(&first, &second).await;
    second.stop().await;
    first.stop().await;
}

/// A copy that cannot advance stops, says why and has the owner restart Enco, while the other
/// copies of the same holder advance. It does so again once the host restarted.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_copy_that_cannot_advance_keeps_no_other_waiting() {
    let (mesh, first, second) = two_nodes((0..2).map(|_| reply("done")).collect()).await;
    let main = second.kernel.open_session("main").await.unwrap();
    let work = second.kernel.open_session("work").await.unwrap();
    first.follows(&second).await;
    let refuse = |sql: String| {
        let database = rusqlite::Connection::open(first.root().join("enco.db")).unwrap();
        database.execute_batch(&sql).unwrap();
    };
    refuse(format!(
        "CREATE TRIGGER refuse BEFORE INSERT ON log WHEN NEW.session_id='{}'
         BEGIN SELECT RAISE(ABORT, 'refused'); END",
        main.id
    ));
    for session in [&main, &work] {
        let mut there = second.kernel.subscribe(session.id).await.unwrap();
        let mut here = first.kernel.subscribe(work.id).await.unwrap();
        say(&second, session.id, "hello", Vec::new()).await;
        finish(&mut there).await;
        if session.id == work.id {
            finish(&mut here).await;
        }
    }
    let place = first.store.elsewhere(main.id).await.unwrap().unwrap();
    assert!(place.copy.stopped.unwrap().contains("refused"));
    let place = first.store.elsewhere(work.id).await.unwrap().unwrap();
    assert_eq!(place.copy.stopped, None);
    let page = first.status().await;
    let attention = page.attention();
    let stopped: Vec<_> = attention
        .iter()
        .filter_map(|item| match item.kind {
            AttentionKind::CopyStopped { root, .. } => Some((root, &item.next.first)),
            _ => None,
        })
        .collect();
    assert_eq!(
        stopped,
        [("main", &vec![Step::AskOwner(OwnerAction::Restart)])]
    );

    refuse("DROP TRIGGER refuse".into());
    let home = first.stop().await;
    let first = space::start(&mesh, home, ScriptedProvider::new(vec![])).await;
    followed(&first, &second).await;
    second.stop().await;
    first.stop().await;
}
