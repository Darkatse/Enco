//! A root has two owners: its entry in the root directory is the control plane's, the Session
//! is the node's it was created to run on. Two nodes over a mesh, with a kernel each.
#![expect(clippy::unwrap_used, reason = "test helpers fail by panicking")]
use crate::support::{space, space::Node, *};
use enco_core::*;
use enco_host::link::Apart;
use enco_kernel::*;
use std::sync::Arc;
use tokio::sync::broadcast;

/// The unarchived roots another member holds, as `node` lists them.
async fn elsewhere(node: &Node) -> Vec<RootElsewhere> {
    let sessions = node.store.sessions().await.unwrap().into_iter();
    sessions
        .filter_map(|session| match session {
            Located::Here(_) => None,
            Located::Elsewhere(root) => Some(root),
        })
        .collect()
}

/// A root created on one node is listed on the other as held elsewhere, naming the holder.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_root_is_held_where_it_was_created_and_listed_elsewhere() {
    let provider = ScriptedProvider::new(vec![]);
    let (_mesh, first, second) = space::two_nodes(provider.clone(), provider).await;
    // A root on the second node has its row there, and none on the founder.
    let root = second.kernel.open_session("work").await.unwrap();
    assert!(second.store.session(root.id).await.unwrap().is_some());
    assert!(first.store.session(root.id).await.unwrap().is_none());
    first.follows(&second).await;
    let listed = elsewhere(&first).await;
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, root.id);
    assert_eq!(listed[0].holder.name.as_str(), "second");
    // And the other way around.
    let own = first.kernel.open_session("main").await.unwrap();
    second.follows(&first).await;
    let listed = elsewhere(&second).await;
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, own.id);
    assert_eq!(listed[0].holder.name.as_str(), "first");
    second.stop().await;
    first.stop().await;
}

/// Everything that needs the Session fails on another node and names the holder, without a
/// command submitted.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_root_held_elsewhere_is_named_by_every_lookup() {
    let provider = ScriptedProvider::new(vec![]);
    let (_mesh, first, second) = space::two_nodes(provider.clone(), provider).await;
    let main = first.kernel.open_session("main").await.unwrap();
    second.follows(&first).await;
    let applied = first.store.control_plane().await.unwrap().applied;

    let held = |error: KernelError| match error {
        KernelError::Lookup(SessionLookupError::HeldElsewhere(root)) => {
            assert_eq!((root.id, root.holder.name.as_str()), (main.id, "first"));
        }
        error => panic!("not HeldElsewhere: {error:?}"),
    };
    held(second.kernel.open_session("main").await.err().unwrap());
    held(second.kernel.find_session("main").await.err().unwrap());
    held(
        second
            .kernel
            .find_session(&main.id.to_string())
            .await
            .err()
            .unwrap(),
    );
    held(
        second
            .kernel
            .find_session("main/child")
            .await
            .err()
            .unwrap(),
    );
    // A name under the root is not the root: archiving it from here archives neither.
    held(second.kernel.archive("main/child").await.err().unwrap());
    // Nothing was submitted: the founder's applied index is what it was.
    assert_eq!(first.store.control_plane().await.unwrap().applied, applied);
    second.stop().await;
    first.stop().await;
}

/// What the Session commits until it is archived and its actor has stopped, which is when a
/// subscription to it ends.
async fn until_stopped(mut entries: broadcast::Receiver<Entry>) -> Vec<Entry> {
    let stopped = async {
        let mut committed = Vec::new();
        loop {
            match entries.recv().await {
                Ok(entry) => committed.push(entry),
                Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => return committed,
            }
        }
    };
    tokio::time::timeout(space::PATIENCE, stopped)
        .await
        .unwrap()
}

/// Whether `entry` records the halt that the control plane's archive of a root brings it.
fn is_archive_halt(entry: &Entry) -> bool {
    matches!(
        &entry.body,
        EntryBody::EventConsumed { event }
            if event.source == EventSource::ControlPlane && matches!(event.body, EventBody::Halt(_))
    )
}

/// The founder archives a root the second node holds while its Run is in flight. The holder
/// follows what it applies: the Run is cancelled where it waits and the Session takes the halt,
/// without any call on that node.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_holder_follows_an_archive_it_applies() {
    let scripted = ScriptedProvider::new(vec![reply("never given")]);
    let paused = Arc::new(PausedProvider::new(scripted, None, true));
    let founder_provider = ScriptedProvider::new(vec![]);
    let (_mesh, first, second) = space::two_nodes(founder_provider, paused.clone()).await;
    let root = second.kernel.open_session("work").await.unwrap();
    let entries = second.kernel.subscribe(root.id).await.unwrap();
    second
        .kernel
        .submit(root.id, EventId::new(), "work".into(), Vec::new())
        .await
        .unwrap();
    tokio::time::timeout(space::PATIENCE, paused.entered.notified())
        .await
        .unwrap();
    first.follows(&second).await;
    let held = elsewhere(&first).await;
    let archived = first.kernel.archive("work").await.unwrap();
    assert!(matches!(archived, Located::Elsewhere(root) if [root.clone()] == *held));

    // The provider is never resumed: only the holder's own signal ends the Run.
    let committed = until_stopped(entries).await;
    assert!(committed.iter().any(is_archive_halt));
    let archived = second.store.session(root.id).await.unwrap().unwrap();
    assert!(archived.archived_at.is_some());
    // The name is free for a new root.
    let again = first.kernel.open_session("work").await.unwrap();
    assert_ne!(again.id, root.id);
    second.stop().await;
    first.stop().await;
}

/// Whether `result` says that `root` is archived, with the history `ids` point at.
fn is_archived<T>(result: Result<T, KernelError>, root: &SessionRecord, ids: &[SessionId]) -> bool {
    matches!(
        result,
        Err(KernelError::Lookup(SessionLookupError::Archived(archived)))
            if archived.name == root.name && archived.ids == ids
    )
}

/// The root directory records that a root is archived, so each node says so of its name and of its
/// ID, whoever held it, and needs no other node to say it. Only the holder has a history to point
/// at.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_archived_root_is_archived_on_every_node() {
    let provider = ScriptedProvider::new(vec![]);
    let (mesh, first, second) = space::two_nodes(provider.clone(), provider).await;
    let root = second.kernel.open_session("work").await.unwrap();
    second.kernel.archive("work").await.unwrap();
    first.follows(&second).await;
    let (a, b) = (first.store.member().node, second.store.member().node);
    mesh.part(a, b, Apart::Dialing { failed: None });
    mesh.part(b, a, Apart::Dialing { failed: None });
    let id = root.id.to_string();
    for (node, ids) in [(&first, &[][..]), (&second, &[root.id][..])] {
        let kernel = &node.kernel;
        assert!(is_archived(kernel.find_session("work").await, &root, ids));
        assert!(is_archived(kernel.open_session(&id).await, &root, ids));
        assert!(is_archived(kernel.archive("work").await, &root, ids));
        assert!(is_archived(kernel.archive(&id).await, &root, ids));
    }
    // The name is free, and leads to the root that has it now.
    let next = first.kernel.open_session("work").await.unwrap();
    assert_ne!(next.id, root.id);
    second.stop().await;
    first.stop().await;
}

/// A node that is behind still finds the root unarchived and has it archived. The control plane
/// decides that another archive took it before, and the node says so too.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_archive_that_comes_second_says_that_the_root_was_archived() {
    let provider = ScriptedProvider::new(vec![]);
    let (mesh, first, second) = space::two_nodes(provider.clone(), provider).await;
    let root = first.kernel.open_session("work").await.unwrap();
    second.follows(&first).await;
    // What the founder decides no longer reaches the second node, whose commands reach it still.
    let (a, b) = (first.store.member().node, second.store.member().node);
    mesh.part(a, b, Apart::Dialing { failed: None });
    first.kernel.archive("work").await.unwrap();
    let mut applied = first.store.applied();
    let earlier = *applied.borrow_and_update();
    let late = async { second.kernel.archive("work").await };
    let decided = async {
        applied.wait_for(|now| *now > earlier).await.unwrap();
        mesh.mend(a, b);
    };
    let both = async { tokio::join!(late, decided) };
    let (late, ()) = tokio::time::timeout(space::PATIENCE, both).await.unwrap();
    assert!(is_archived(late, &root, &[]));
    second.stop().await;
    first.stop().await;
}

/// Parted in both directions, the founder's archive is still decided; the holder's Session
/// still takes an input and answers, and follows the archive once the pair is mended.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_archive_decided_apart_is_followed_once_mended() {
    let second_provider = ScriptedProvider::new(vec![reply("still answering")]);
    let founder_provider = ScriptedProvider::new(vec![]);
    let (mesh, first, second) = space::two_nodes(founder_provider, second_provider).await;
    let root = second.kernel.open_session("work").await.unwrap();
    first.follows(&second).await;
    let (a, b) = (first.store.member().node, second.store.member().node);
    mesh.part(a, b, Apart::Dialing { failed: None });
    mesh.part(b, a, Apart::Dialing { failed: None });
    // The founder leads, so it decides alone.
    first.kernel.archive("work").await.unwrap();
    // The holder knows nothing of it yet: the Session takes an input and answers.
    let mut entries = second.kernel.subscribe(root.id).await.unwrap();
    second
        .kernel
        .submit(root.id, EventId::new(), "still there".into(), Vec::new())
        .await
        .unwrap();
    finish(&mut entries).await;
    let unarchived = second.store.session(root.id).await.unwrap().unwrap();
    assert!(unarchived.archived_at.is_none());
    // Mended, the holder applies the archive, and its idle Session is woken to take the halt.
    mesh.mend(a, b);
    mesh.mend(b, a);
    let committed = until_stopped(entries).await;
    assert!(committed.iter().any(is_archive_halt));
    second.stop().await;
    first.stop().await;
}
