//! Two members keep one connection, which the one that reaches the other dials again whenever it
//! is lost.
use crate::support::{Node, SPACE, free_address, until};
use enco_host::link::LinkStanding;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_members_connect_and_connect_again_after_one_restarts() {
    let dialer = Node::new("laptop", &[]);
    let listener = Node::new("vps", &[free_address()]);
    let members = [&dialer.member, &listener.member];
    let connected = |link: &LinkStanding| *link == LinkStanding::Connected;

    let dialing = dialer.bind(SPACE, &members).await;
    let listening = listener.bind(SPACE, &members).await;
    until(&dialing, &listener.member, connected).await;
    until(&listening, &dialer.member, connected).await;

    listening.close().await.unwrap();
    // A closed link lets go of its port once it is dropped.
    drop(listening);
    let apart = |link: &LinkStanding| matches!(link, LinkStanding::Dialing { .. });
    until(&dialing, &listener.member, apart).await;

    // The same node again: the same keys at the same address.
    let listening = listener.bind(SPACE, &members).await;
    assert_eq!(
        listening.standings()[&dialer.member.node],
        LinkStanding::Awaited
    );
    until(&dialing, &listener.member, connected).await;
    until(&listening, &dialer.member, connected).await;

    dialing.close().await.unwrap();
    let awaited = |link: &LinkStanding| *link == LinkStanding::Awaited;
    until(&listening, &dialer.member, awaited).await;
    listening.close().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_members_that_declare_no_address_have_no_route() {
    let (one, other) = (Node::new("laptop", &[]), Node::new("phone", &[]));
    let link = one.bind(SPACE, &[&one.member, &other.member]).await;
    assert_eq!(link.standings()[&other.member.node], LinkStanding::NoRoute);
    link.close().await.unwrap();
}
