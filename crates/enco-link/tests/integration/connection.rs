//! Two members keep connected: the one that reaches the other dials it again whenever the
//! connection is lost.
use crate::support::{Node, SPACE, free_address, listed, released, until};
use enco_core::{EndpointId, IdentityKey, Member};
use enco_host::link::{Apart, Link, LinkState};
use tokio::sync::watch;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_members_connect_and_connect_again_after_one_restarts() {
    let dialer = Node::new("laptop", &[]);
    let address = free_address();
    let listener = Node::new("vps", &[address]);
    let members = [&dialer.member, &listener.member];
    let connected = |link: &LinkState| *link == LinkState::Connected;

    let dialing = dialer.bind(SPACE, &members).await;
    let listening = listener.bind(SPACE, &members).await;
    until(&dialing, &listener.member, connected).await;
    until(&listening, &dialer.member, connected).await;

    listening.close().await.unwrap();
    // A closed link gives its port back once it is dropped, a moment after the drop.
    drop(listening);
    let apart = |link: &LinkState| matches!(link, LinkState::Apart(Apart::Dialing { .. }));
    until(&dialing, &listener.member, apart).await;

    // The same node again: the same keys at the same address, once its port is free as a
    // restarted process finds it.
    released(address).await;
    let listening = listener.bind(SPACE, &members).await;
    assert_eq!(
        listening.states()[&dialer.member.node],
        LinkState::Apart(Apart::Awaited { failed: None })
    );
    until(&dialing, &listener.member, connected).await;
    until(&listening, &dialer.member, connected).await;

    dialing.close().await.unwrap();
    let awaited = |link: &LinkState| *link == LinkState::Apart(Apart::Awaited { failed: None });
    until(&listening, &dialer.member, awaited).await;
    listening.close().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_members_that_declare_no_address_have_no_route() {
    let (one, other) = (Node::new("laptop", &[]), Node::new("phone", &[]));
    let link = one.bind(SPACE, &[&one.member, &other.member]).await;
    assert_eq!(
        link.states()[&other.member.node],
        LinkState::Apart(Apart::NoRoute)
    );
    link.close().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_member_whose_record_cannot_be_read_is_not_linked_while_the_others_are() {
    let node = Node::new("vps", &[free_address()]);
    let laptop = Node::new("laptop", &[]);
    let bad_identity = Member {
        identity_key: IdentityKey::new("not a key".into()),
        ..Node::new("bad-identity", &[]).member
    };
    let bad_endpoint = Member {
        endpoint: EndpointId::new("not an endpoint".into()),
        ..Node::new("bad-endpoint", &[]).member
    };

    let members = [&node.member, &laptop.member, &bad_identity];
    let (joined, members) = watch::channel(listed(&members));
    let link = node.bind_following(SPACE, members).await;
    let invalid = |link: &LinkState| matches!(link, LinkState::Apart(Apart::InvalidRecord { .. }));
    assert!(invalid(&link.states()[&bad_identity.node]));
    assert_eq!(
        link.states()[&laptop.member.node],
        LinkState::Apart(Apart::Awaited { failed: None })
    );

    let with_endpoint = [&node.member, &laptop.member, &bad_identity, &bad_endpoint];
    joined.send_replace(listed(&with_endpoint));
    until(&link, &bad_endpoint, invalid).await;
    assert_eq!(
        link.states()[&laptop.member.node],
        LinkState::Apart(Apart::Awaited { failed: None })
    );

    link.close().await.unwrap();
}
