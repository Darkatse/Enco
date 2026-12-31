//! A node is removed from the Space: it stops for good once it learns so, its name is free for
//! another node, and what it leaves behind is listed until it is dealt with. Nodes over a mesh,
//! with a kernel each.
#![expect(clippy::unwrap_used, reason = "test helpers fail by panicking")]
use crate::support::{
    space::{self, PATIENCE, apply, caught_up, write_configuration},
    *,
};
use enco_core::*;
use enco_host::{
    Entrant, JoinAs, OpenStoreError, SpaceStore,
    membership::{Applicant, JoinRefused, Refusal, RemoveError},
    status::{AttentionKind, CallStep, FixTarget, OwnerAction, Status, Step},
};
use enco_kernel::*;
use tokio_util::sync::CancellationToken;

/// What `page` lists as left by a removed node, each with its next steps.
fn left(page: &Status) -> Vec<(String, Vec<Step>)> {
    page.attention()
        .into_iter()
        .filter_map(|item| match item.kind {
            AttentionKind::SecretsKnownToRemovedNode { removed, .. } => {
                Some((removed.name.to_string(), item.next.first))
            }
            AttentionKind::MisnamedNodes { entry } => {
                let names: Vec<_> = entry.nodes.iter().map(|node| node.name.as_str()).collect();
                let entry = format!("{} names {}", entry.table, names.join(", "));
                Some((entry, item.next.first))
            }
            _ => None,
        })
        .collect()
}

fn name(name: &str) -> NodeName {
    name.parse().unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_removed_node_stops_for_good_and_its_name_is_free_again() {
    let provider = ScriptedProvider::new(vec![]);
    let (mesh, first, second) = space::two_nodes(provider.clone(), provider).await;
    let member = second.store.member().clone();
    let third = tempfile::tempdir().unwrap();
    space::join(&mesh, &first, third.path(), "third").await;
    second.follows(&first).await;

    // Any member removes one that follows, through the one that leads; not itself, and not the
    // one whose vote the control plane needs.
    let of_itself = second.membership.remove(&name("second")).await;
    assert!(matches!(of_itself, Err(RemoveError::ThisNode { .. })));
    let of_the_voter = second.membership.remove(&name("first")).await;
    assert!(matches!(of_the_voter, Err(RemoveError::StillVotes { .. })));
    second.membership.remove(&name("third")).await.unwrap();
    let gone = first.membership.remove(&name("third")).await;
    let Err(RemoveError::NotAMember { members, .. }) = gone else {
        panic!("the third is no member any more: {gone:?}");
    };
    assert_eq!(members, [name("first"), name("second")]);

    let value = SecretValue::new("value".into()).unwrap();
    let set = first
        .vault
        .set("token".parse().unwrap(), value, Scope::Space);
    set.await.unwrap();

    // The removed node learns of it from a member it connects with, stops, and does not start again
    // in any way.
    first.membership.remove(&name("second")).await.unwrap();
    mesh.tell_removed(member.node);
    let learned = tokio::time::timeout(PATIENCE, second.store.space().removed());
    learned.await.unwrap();
    let home = second.stop().await;
    let paths = || space::paths(home.path());
    let entrant = || -> Result<Entrant, OpenStoreError> { panic!("the store has its node") };
    let opened = SpaceStore::open(paths()).await.err();
    assert!(matches!(opened, Some(OpenStoreError::Removed)));
    let founded = SpaceStore::found(&paths(), entrant).await.err();
    assert!(matches!(founded, Some(OpenStoreError::Removed)));
    let entering = |_| entrant();
    let joining = SpaceStore::joining(&paths(), JoinAs::FullNode, entering)
        .await
        .err();
    assert!(matches!(joining, Some(OpenStoreError::Removed)));

    // Nor is it let in again under its identity, while another node takes its name.
    let issued = first.membership.issue_ticket().await.unwrap();
    let (applicant, answered) = Applicant::new(issued.ticket.secret(), member.clone());
    first.membership.join(applicant).await;
    let node = member.node;
    assert_eq!(
        answered.await.unwrap(),
        Err(Refusal::Join(JoinRefused::Removed { node }))
    );
    let namesake = tempfile::tempdir().unwrap();
    space::join(&mesh, &first, namesake.path(), "second").await;
    // What is left to do about the first of that name is not taken for the other's.
    let page = first.status().await;
    let left = page
        .attention()
        .into_iter()
        .find_map(|item| match item.kind {
            AttentionKind::SecretsKnownToRemovedNode {
                removed,
                name_taken,
            } => Some((removed.node, name_taken)),
            _ => None,
        });
    assert_eq!(left, Some((node, true)));
    first.stop().await;
}

/// A join that was cut short after the node became a member ends when the node was removed
/// before it took the log: no log reaches it any more, and it is told.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_node_removed_before_its_join_ends_is_told_so() {
    let mesh = Mesh::default();
    let first = space::founded(&mesh, ScriptedProvider::new(vec![])).await;
    let home = tempfile::tempdir().unwrap();
    let joining = space::admitted(&first, home.path(), "second").await;
    let node = joining.own().node;
    first.membership.remove(&name("second")).await.unwrap();
    mesh.tell_removed(node);
    let never = CancellationToken::new();
    let followed = tokio::time::timeout(PATIENCE, joining.follow(mesh.link(node), &never));
    let ended = followed.await.unwrap().err();
    assert!(matches!(ended, Some(OpenStoreError::Removed)), "{ended:?}");
    first.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn what_a_removed_node_leaves_is_listed_until_it_is_dealt_with() {
    let provider = ScriptedProvider::new(vec![]);
    let (mesh, first, second) = space::two_nodes(provider.clone(), provider.clone()).await;
    let token: SecretName = "token".parse().unwrap();
    let set = |value: &str| {
        let value = SecretValue::new(value.into()).unwrap();
        first.vault.set(token.clone(), value, Scope::Space)
    };
    set("old").await.unwrap();
    let mut document = configuration();
    document["endpoint"]["local"] = document["endpoint"]["reply"].clone();
    document["endpoint"]["local"]["nodes"] = serde_json::json!(["second"]);
    // The second node registers it, and its registrations keep naming it.
    write_configuration(&second, &document);
    apply(&second).await;
    let notes = second.kernel.open_session("notes").await.unwrap();
    space::home_followed(&first, &second).await;
    assert_eq!(left(&first.status().await), []);

    let removed = first.membership.remove(&name("second")).await.unwrap();
    assert_eq!(removed.knows, std::slice::from_ref(&token));
    second.stop().await;
    let page = first.status().await;
    let replace = Step::AskOwner(OwnerAction::ReplaceSecrets {
        names: vec![token.clone()],
    });
    let fix = Step::Fix(FixTarget::Table {
        scope: Scope::Space,
        name: "endpoint.local".into(),
    });
    assert_eq!(
        left(&page),
        [
            ("second".into(), vec![replace]),
            (
                "endpoint.local names second".into(),
                vec![fix, CallStep::Register.into()]
            ),
        ]
    );

    // The root it held says so to whoever acts on it, and is archived from here.
    let found = first.kernel.open_session("notes").await.unwrap();
    assert_eq!(found.id, notes.id);
    let text = "still there?".into();
    let said = first
        .kernel
        .submit(notes.id, EventId::new(), text, Vec::new());
    assert_eq!(said.await.unwrap(), Accepted::New);
    let halted = first.kernel.halt(notes.id).await.unwrap();
    let archived = first.kernel.archive("notes").await.unwrap();
    for outcome in [halted, archived] {
        assert!(matches!(outcome, Place::Elsewhere(place) if place.holder.removed));
    }
    first.kernel.open_session("notes").await.unwrap();

    // A node that joins now runs the registered configuration, which names the removed one.
    let home = tempfile::tempdir().unwrap();
    space::join(&mesh, &first, home.path(), "third").await;
    let third = space::start(&mesh, home, provider).await;
    let status = caught_up(&third, &first).await;
    assert!(status.behind.is_none());
    third.stop().await;

    // A change of the configuration is refused while it still names the node.
    document["owner"]["timezone"] = "Asia/Tokyo".into();
    write_configuration(&first, &document);
    let initiator = Initiator::Owner { reason: None };
    let refused = first
        .development
        .apply(
            first.kernel.registry(),
            initiator,
            &CancellationToken::new(),
        )
        .await;
    let refused = refused.err().unwrap().to_string();
    for fact in ["endpoint.local", "second"] {
        assert!(refused.contains(fact), "{refused}");
    }

    // Dealt with, nothing is left.
    document["endpoint"]
        .as_object_mut()
        .unwrap()
        .remove("local");
    write_configuration(&first, &document);
    apply(&first).await;
    set("new").await.unwrap();
    assert_eq!(left(&first.status().await), []);

    // Nor when this node goes back to the configuration that named the node: what the owner is
    // to mend is the registered one, which is mended.
    first.kernel.registry().rollback().await.unwrap();
    let page = first.status().await;
    let configuration = &page.development.configuration.registry;
    assert_ne!(configuration.running, configuration.registered);
    assert_eq!(left(&page), []);
    first.stop().await;
}
