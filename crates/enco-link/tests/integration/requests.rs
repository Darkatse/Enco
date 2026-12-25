//! Requests pass both ways on the connection two members hold, which outlasts a change of where
//! they are reached, and a member that joins the Space while a link runs is linked.
#![expect(clippy::unwrap_used, reason = "test helpers fail by panicking")]
use crate::support::{Node, SPACE, free_address, listed, until, within};
use enco_core::Addresses;
use enco_host::link::{
    Apart, DialFailure, Incoming, Link, LinkState, MESSAGE_MAX_BYTES, Unreached,
};
use enco_link::IrohLink;
use tokio::sync::watch;

/// Answer the next request `link` receives with what `answer` makes of it, and check that it names
/// its sender, `from`.
async fn answer(link: &IrohLink, from: &Node, answer: impl FnOnce(&[u8]) -> Vec<u8>) {
    let incoming: Incoming = within(link.incoming()).await.unwrap();
    assert_eq!(incoming.from(), from.member.node);
    let answered = answer(incoming.request());
    incoming.answer(answered);
}

fn connected(link: &LinkState) -> bool {
    *link == LinkState::Connected
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_request_is_answered_by_the_member_it_goes_to_whichever_end_dialed() {
    let dialer = Node::new("laptop", &[]);
    let listener = Node::new("vps", &[free_address()]);
    let members = [&dialer.member, &listener.member];
    let dialing = dialer.bind(SPACE, &members).await;
    let listening = listener.bind(SPACE, &members).await;
    until(&dialing, &listener.member, connected).await;
    until(&listening, &dialer.member, connected).await;

    let reversed = |request: &[u8]| request.iter().rev().copied().collect();
    // A request as long as one may be, and an empty answer, arrive whole.
    let longest = vec![7; MESSAGE_MAX_BYTES];
    let asked = dialing.request(listener.member.node, longest.clone());
    let (answered, ()) = tokio::join!(
        within(asked),
        answer(&listening, &dialer, |request| {
            assert_eq!(request, longest);
            Vec::new()
        })
    );
    assert_eq!(answered.unwrap(), Vec::<u8>::new());
    // The end that was dialed asks on the same connection.
    let asked = listening.request(dialer.member.node, b"abc".to_vec());
    let (answered, ()) = tokio::join!(within(asked), answer(&dialing, &listener, reversed));
    assert_eq!(answered.unwrap(), b"cba");

    // A longer request finds no answer, and one the host lets go of may have reached the member.
    let too_long = dialing.request(listener.member.node, vec![0; MESSAGE_MAX_BYTES + 1]);
    assert!(matches!(
        within(too_long).await,
        Err(Unreached::Unanswered { .. })
    ));
    let asked = dialing.request(listener.member.node, b"dropped".to_vec());
    let dropped = async { drop(within(listening.incoming()).await.unwrap()) };
    let (answered, ()) = tokio::join!(within(asked), dropped);
    assert!(matches!(answered, Err(Unreached::Unanswered { .. })));

    // A closed link takes no more requests, and a member no connection is held with is apart:
    // nothing was sent.
    listening.close().await.unwrap();
    assert!(within(listening.incoming()).await.is_none());
    let apart = |link: &LinkState| !connected(link);
    until(&dialing, &listener.member, apart).await;
    let asked = dialing.request(listener.member.node, b"late".to_vec());
    assert!(matches!(
        within(asked).await,
        Err(Unreached::Apart(Some(_)))
    ));
    dialing.close().await.unwrap();
}

/// The host that has a request hears once its sender gives it up, and the request leaves room for
/// another: more follow than a connection keeps open at once, though the host lets go of none.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_request_given_up_leaves_room_though_the_host_still_has_it() {
    const REQUESTS: usize = 150;
    let dialer = Node::new("laptop", &[]);
    let listener = Node::new("vps", &[free_address()]);
    let members = [&dialer.member, &listener.member];
    let dialing = dialer.bind(SPACE, &members).await;
    let listening = listener.bind(SPACE, &members).await;
    until(&dialing, &listener.member, connected).await;

    let mut held = Vec::new();
    for _ in 0..REQUESTS {
        let asked = dialing.request(listener.member.node, b"wait".to_vec());
        let mut incoming = tokio::select! {
            answered = asked => panic!("no one answered: {answered:?}"),
            incoming = within(listening.incoming()) => incoming.unwrap(),
        };
        within(incoming.given_up()).await;
        held.push(incoming);
    }
    let asked = dialing.request(listener.member.node, b"last".to_vec());
    let (answered, ()) = tokio::join!(within(asked), answer(&listening, &dialer, <[u8]>::to_vec));
    assert_eq!(answered.unwrap(), b"last");
    dialing.close().await.unwrap();
    listening.close().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_change_of_where_a_member_is_reached_leaves_the_connection_held_with_it() {
    let laptop = Node::new("laptop", &[]);
    let mut server = Node::new("vps", &[free_address()]);
    let later = Node::new("box", &[]);
    let members = [&laptop.member, &server.member];
    let (changing, following) = watch::channel(listed(&members));
    let dialing = laptop.bind_following(SPACE, following).await;
    let listening = server.bind(SPACE, &members).await;
    until(&dialing, &server.member, connected).await;

    // The laptop learns that the server declares no address, so it could not dial it again. It
    // learns of another member in the same step, which shows that it has taken the step.
    server.member.addresses = Addresses::default();
    changing.send_replace(listed(&[&laptop.member, &server.member, &later.member]));
    until(&dialing, &later.member, |_| true).await;
    for request in [b"one", b"two"] {
        let asked = dialing.request(server.member.node, request.to_vec());
        let (answered, ()) =
            tokio::join!(within(asked), answer(&listening, &laptop, <[u8]>::to_vec));
        assert_eq!(answered.unwrap(), request);
    }

    dialing.close().await.unwrap();
    listening.close().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_member_that_joins_while_a_link_runs_is_linked() {
    let founder = Node::new("vps", &[free_address()]);
    let joiner = Node::new("laptop", &[]);
    let (joined, members) = watch::channel(listed(&[&founder.member]));
    let listening = founder.bind_following(SPACE, members).await;
    assert!(listening.states().is_empty());

    // The node that joins knows the founder first, and is turned away until it has joined the
    // founder's Space.
    let dialing = joiner.bind(SPACE, &[&founder.member, &joiner.member]).await;
    let refused = |link: &LinkState| matches!(link, LinkState::Apart(Apart::Dialing { failed: Some(failure) }) if *failure == DialFailure::Refused);
    until(&dialing, &founder.member, refused).await;
    joined.send_replace(listed(&[&founder.member, &joiner.member]));
    until(&listening, &joiner.member, connected).await;
    until(&dialing, &founder.member, connected).await;

    // The other way: a member that listens joins, and the link that runs dials it.
    let later = Node::new("box", &[free_address()]);
    let all = [&founder.member, &joiner.member, &later.member];
    let awaited = later.bind(SPACE, &all).await;
    let (joined_here, members) = watch::channel(listed(&[&founder.member, &joiner.member]));
    dialing.close().await.unwrap();
    let dialing = joiner.bind_following(SPACE, members).await;
    joined_here.send_replace(listed(&all));
    until(&dialing, &later.member, connected).await;
    until(&awaited, &joiner.member, connected).await;

    for link in [dialing, awaited, listening] {
        link.close().await.unwrap();
    }
}
