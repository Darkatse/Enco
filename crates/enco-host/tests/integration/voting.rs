//! Who votes, named by the owner as one list: any one of three may go then, the node that founded
//! the Space as well. Nodes over a mesh, with a kernel each.
#![expect(clippy::unwrap_used, reason = "test helpers fail by panicking")]
use crate::support::{
    space::{self, Node, PATIENCE, apply, write_configuration},
    *,
};
use enco_core::*;
use enco_host::{
    SpaceStore,
    development::RewindArguments,
    link::Apart,
    membership::{RemoveError, VotersError},
    secrets::VaultError,
    status::SpaceView,
};
use enco_kernel::*;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

fn name(name: &str) -> NodeName {
    name.parse().unwrap()
}

fn names(names: &[&str]) -> Vec<NodeName> {
    names.iter().map(|one| name(one)).collect()
}

fn sorted(names: &[NodeName]) -> Vec<NodeName> {
    let mut names = names.to_vec();
    names.sort();
    names
}

/// A Space founded by `first`, which votes alone, with the full node `second` and a witness that
/// joined it; the witness runs over the store alone.
async fn founder_second_and_witness() -> (Mesh, Node, Node, Arc<SpaceStore>, tempfile::TempDir) {
    let provider = ScriptedProvider::new(vec![]);
    let (mesh, first, second) = space::two_nodes(provider.clone(), provider).await;
    let home = tempfile::tempdir().unwrap();
    space::join_as_witness(&mesh, &first, home.path(), "witness").await;
    let opened = SpaceStore::open(space::paths(home.path())).await.unwrap();
    let link = mesh.link(opened.member().node);
    let witness = opened.serve(link, runtime_clock()).await.unwrap();
    second.follows(&first).await;
    (mesh, first, second, witness, home)
}

fn part_both(mesh: &Mesh, one: NodeId, other: NodeId) {
    for (from, to) in [(one, other), (other, one)] {
        mesh.part(from, to, Apart::Dialing { failed: None });
    }
}

#[tokio::test(start_paused = true)]
async fn once_three_vote_the_founder_may_go_and_the_others_go_on_deciding() {
    let (mesh, first, second, witness, _home) = founder_second_and_witness().await;
    let node = |of: &Node| of.store.member().node;
    let ids = [node(&first), node(&second), witness.member().node];

    // What is wrong with a list is said, and nothing changes.
    let named = first
        .membership
        .set_voters(&names(&["first", "third"]))
        .await;
    let Err(VotersError::NotMembers { names: unknown, .. }) = named else {
        panic!("{named:?}");
    };
    assert_eq!(unknown, names(&["third"]));
    mesh.part(ids[0], ids[2], Apart::Dialing { failed: None });
    let three = names(&["first", "second", "witness"]);
    let named = first.membership.set_voters(&three).await;
    let Err(VotersError::NotConnected { names: apart }) = named else {
        panic!("{named:?}");
    };
    assert_eq!(apart, names(&["witness"]));
    mesh.mend(ids[0], ids[2]);
    let named = first.membership.set_voters(&three[..2]).await;
    assert!(matches!(named, Err(VotersError::Even)), "{named:?}");
    let named = first.membership.set_voters(&three[2..]).await;
    assert!(
        matches!(&named, Err(VotersError::TooManyWitnesses { witnesses }) if *witnesses == three[2..]),
        "{named:?}"
    );
    let view = SpaceView::read(first.store.space()).await.unwrap();
    assert_eq!(view.voters, [ids[0]].into());

    let main = first.kernel.open_session("main").await.unwrap();

    // The answer comes once the three vote, whichever node was asked.
    let named = second.membership.set_voters(&three).await.unwrap();
    assert_eq!(sorted(&named.voters), three);
    assert!(!named.changing);

    // The founder decides one more change with the witness alone, and is gone for good before the
    // second node hears of it. What it registered names content that no one else holds.
    part_both(&mesh, ids[0], ids[1]);
    let mut document = configuration();
    document["run"] = serde_json::json!({"max_rounds": 7});
    write_configuration(&first, &document);
    apply(&first).await;
    let lost = first.store.control_plane().await.unwrap().registration;
    part_both(&mesh, ids[0], ids[2]);

    // The second node goes on: it creates a root, takes over the one the founder holds, and
    // registers its own home.
    second.kernel.open_session("work").await.unwrap();
    let taken = second.kernel.take_over(CommandId::new(), "main");
    let (root, came_to) = taken.await.unwrap();
    assert_eq!(root.id, main.id);
    assert!(matches!(came_to, Takeover::Done { .. }), "{came_to:?}");
    let latest = second.store.control_plane().await.unwrap().registration;
    assert_eq!(latest, lost);
    std::fs::write(second.root().join("AGENTS.md"), "Guide.\n").unwrap();
    apply(&second).await;
    // A file that the lost registration changed is written back from the one before first.
    let never = CancellationToken::new();
    let rewound = second.development.rewind(
        second.kernel.registry(),
        RewindArguments {
            registration: RegistrationId(1).into(),
            paths: Some(vec![IntentPath::Configuration]),
            overwrite: true,
        },
        &never,
    );
    rewound.await.unwrap();
    document["run"] = serde_json::json!({"max_rounds": 8});
    write_configuration(&second, &document);
    apply(&second).await;
    let status = second.kernel.registry().status().await.unwrap();
    assert!(status.behind.is_none(), "{:?}", status.behind);
    assert_eq!(second.store.space().unavailable(), None);

    second.stop().await;
    witness.close().await.unwrap();
    first.stop().await;
}

/// A node that starts waits for no other: one voter of three that comes up by itself has what it
/// holds, and says whom it lacks. The Space decides again once a second one is there.
#[tokio::test(start_paused = true)]
async fn one_voter_of_three_starts_by_itself_and_says_whom_it_lacks() {
    let (mesh, first, second, witness, _home) = founder_second_and_witness().await;
    let three = names(&["first", "second", "witness"]);
    first.membership.set_voters(&three).await.unwrap();
    let main = first.kernel.open_session("main").await.unwrap();
    second.follows(&first).await;
    let here = first.store.member().node;
    let away = [second.store.member().node, witness.member().node];
    witness.close().await.unwrap();
    let homes = [first.stop().await, second.stop().await];
    for there in away {
        part_both(&mesh, here, there);
    }

    let provider = ScriptedProvider::new(vec![]);
    let [first, second] = homes;
    let first = space::start(&mesh, first, provider.clone()).await;
    let held = sessions_here(&first.kernel).await;
    assert_eq!(
        held.iter().map(|(root, _)| root.id).collect::<Vec<_>>(),
        [main.id]
    );
    let refused = first.kernel.open_session("work").await.err().unwrap();
    let KernelError::Control(ControlError::Unavailable(refused)) = refused else {
        panic!("{refused:?}");
    };
    let Unavailable::OutOfReach { missing } = &refused else {
        panic!("{refused:?}");
    };
    let missing: Vec<_> = missing.iter().map(|missing| missing.node.clone()).collect();
    assert_eq!(sorted(&missing), names(&["second", "witness"]));
    assert_eq!(first.store.space().unavailable(), Some(refused));

    for (from, to) in [(here, away[0]), (away[0], here)] {
        mesh.mend(from, to);
    }
    let second = space::start(&mesh, second, provider).await;
    first.kernel.open_session("work").await.unwrap();
    assert_eq!(first.store.space().unavailable(), None);
    second.stop().await;
    first.stop().await;
}

/// The one that leads takes no command once it knows that it has no majority, be it its own or one
/// that another node hands over. Nothing enters the log, so nothing takes effect later.
#[tokio::test(start_paused = true)]
async fn a_node_that_leads_a_minority_takes_no_command() {
    let (mesh, first, second, witness, _home) = founder_second_and_witness().await;
    let third_home = tempfile::tempdir().unwrap();
    space::join(&mesh, &first, third_home.path(), "third").await;
    let third = space::start(&mesh, third_home, ScriptedProvider::new(vec![])).await;
    let three = names(&["first", "second", "witness"]);
    first.membership.set_voters(&three).await.unwrap();
    third.follows(&first).await;

    // The first and the third are left with each other.
    let node = |of: &Node| of.store.member().node;
    let away = [node(&second), witness.member().node];
    for here in [node(&first), node(&third)] {
        for there in away {
            part_both(&mesh, here, there);
        }
    }
    let decided = first.store.applied().borrow().unwrap();
    let mut unreached = names(&["second", "witness"]);
    unreached.sort();
    for left in [&first, &third] {
        let value = SecretValue::new("value".into()).unwrap();
        let set = left
            .vault
            .set("token".parse().unwrap(), value, Scope::Space);
        let refused = set.await.unwrap_err();
        let VaultError::Control(ControlError::Unavailable(Unavailable::OutOfReach { missing })) =
            &refused
        else {
            panic!("{refused:?}");
        };
        let missing: Vec<_> = missing.iter().map(|missing| missing.node.clone()).collect();
        assert_eq!(sorted(&missing), unreached);
    }

    for here in [node(&first), node(&third)] {
        for there in away {
            mesh.mend(here, there);
            mesh.mend(there, here);
        }
    }
    first.kernel.open_session("work").await.unwrap();
    assert_eq!(*first.store.applied().borrow(), Some(decided + 1));

    third.stop().await;
    second.stop().await;
    witness.close().await.unwrap();
    first.stop().await;
}

#[tokio::test(start_paused = true)]
async fn a_node_is_removed_only_once_its_vote_is_needed_no_more() {
    let (mesh, first, second, witness, _home) = founder_second_and_witness().await;
    let third_home = tempfile::tempdir().unwrap();
    space::join(&mesh, &first, third_home.path(), "third").await;
    let third = space::start(&mesh, third_home, ScriptedProvider::new(vec![])).await;
    second.follows(&third).await;
    let founder = first.store.member().node;

    // The founder decides by itself that the three others vote, and reaches only one of them: the
    // change is recorded, and cannot be completed.
    let unreached = [third.store.member().node, witness.member().node];
    for node in unreached {
        mesh.part(founder, node, Apart::Dialing { failed: None });
    }
    let others = names(&["second", "third", "witness"]);
    let named = second.membership.set_voters(&others).await.unwrap();
    assert_eq!(sorted(&named.voters), others);
    assert!(named.changing);
    // Without the founder the others would never come to a majority.
    let removed = second.membership.remove(&name("first")).await;
    assert!(
        matches!(&removed, Err(RemoveError::VoteStillNeeded { name }) if name.as_str() == "first"),
        "{removed:?}"
    );

    // Once it reaches them the change completes by itself, and the founder can go.
    for node in unreached {
        mesh.mend(founder, node);
    }
    second.membership.remove(&name("first")).await.unwrap();
    mesh.tell_removed(founder);
    let learned = tokio::time::timeout(PATIENCE, first.store.space().removed());
    learned.await.unwrap();
    first.stop().await;
    second.kernel.open_session("work").await.unwrap();

    third.stop().await;
    second.stop().await;
    witness.close().await.unwrap();
}
