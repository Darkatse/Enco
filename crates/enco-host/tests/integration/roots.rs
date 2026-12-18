//! A root has two owners: its entry in the root directory is the control plane's, the Session
//! is the node's it was created to run on. Two nodes over a mesh, with a kernel each.
#![expect(clippy::unwrap_used, reason = "test helpers fail by panicking")]
use crate::support::{space, space::Node, *};
use enco_core::*;
use enco_host::link::LinkStanding;
use enco_kernel::*;
use std::sync::Arc;
use tokio::sync::broadcast;

/// The root another member holds that `node`'s directory lists under `name`.
async fn elsewhere(node: &Node, name: &str) -> RootElsewhere {
    let roots = node.store.roots_elsewhere().await.unwrap();
    let named = roots.into_iter().find(|root| root.name.as_str() == name);
    named.unwrap()
}

/// A root created on one node is the other's `roots_elsewhere`, naming the holder.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_root_is_held_where_it_was_created_and_listed_elsewhere() {
    let provider = ScriptedProvider::new(vec![]);
    let (_mesh, first, second) = space::two_nodes(provider.clone(), provider).await;
    // A root on the second node has its row there, and none on the founder.
    let root = second.kernel.open_session("work").await.unwrap();
    assert!(second.store.session(root.id).await.unwrap().is_some());
    assert!(first.store.session(root.id).await.unwrap().is_none());
    first.follows(&second).await;
    let listed = first.store.roots_elsewhere().await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, root.id);
    assert_eq!(listed[0].holder.as_str(), "second");
    // And the other way around.
    let own = first.kernel.open_session("main").await.unwrap();
    second.follows(&first).await;
    let listed = elsewhere(&second, "main").await;
    assert_eq!((listed.id, listed.holder.as_str()), (own.id, "first"));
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
            assert_eq!((root.id, root.holder.as_str()), (main.id, "first"));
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
    let held = elsewhere(&first, "work").await;
    first.kernel.archive_elsewhere(&held).await.unwrap();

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
    mesh.part(a, b, LinkStanding::Dialing { failed: None });
    mesh.part(b, a, LinkStanding::Dialing { failed: None });
    // The founder leads, so it decides alone.
    let held = elsewhere(&first, "work").await;
    first.kernel.archive_elsewhere(&held).await.unwrap();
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
