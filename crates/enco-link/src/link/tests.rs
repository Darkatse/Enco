//! Which connections a pair of members keeps, and what becomes of the requests on them.
use super::{Known, MEMBERS_ALPN};
use crate::{
    admission::Admitted, binding::bound, endpoint, exchange::ThisNode, identity::IdentityPair,
    install_crypto_provider, peer::Peer, record::Record, relay::PinnedRelays, request,
    route::Route,
};
use enco_core::{Addresses, Member, MemberKind, NodeId, SealingKey};
use enco_space::SPACE_VERSION;
use futures_util::{
    future::{join_all, try_join_all},
    poll,
};
use iroh::{Endpoint, EndpointAddr, TransportAddr};
use std::{net::Ipv4Addr, pin::pin, sync::Arc};
use tokio::sync::mpsc;

/// One end of a pair of members, with an endpoint of its own on the loopback interface.
struct End {
    this: ThisNode,
    endpoint: Endpoint,
    member: Member,
}

impl End {
    async fn new(name: &str) -> Self {
        install_crypto_provider();
        let identity = IdentityPair::parse(&IdentityPair::generate().unwrap()).unwrap();
        let key = endpoint::parse_secret(&endpoint::generate()).unwrap();
        let member = Member {
            node: NodeId::new(),
            name: name.parse().unwrap(),
            kind: MemberKind::full(SealingKey::new(format!("key of {name}"))),
            identity_key: identity.public(),
            endpoint: endpoint::id(&key),
            addresses: Addresses::default(),
            relay: None,
        };
        let none = PinnedRelays::new(None);
        Self {
            this: ThisNode {
                node: member.node,
                identity,
                space: SPACE_VERSION,
            },
            endpoint: bound(key, &member.addresses, &none).await.unwrap(),
            member,
        }
    }

    /// `other` as this end meets it.
    fn meet(&self, other: &Self) -> Arc<Peer> {
        let record = Record::read(&other.member).unwrap();
        let addresses = other.member.addresses.clone();
        Arc::new(Peer::new(record, addresses, Route::Dial))
    }

    /// A connection this end dials with `other`, as this end and as `other` hold it.
    async fn dial(&self, other: &Self) -> (Admitted, Admitted) {
        let sockets = other.endpoint.bound_sockets();
        let port = sockets.iter().find(|socket| socket.is_ipv4()).unwrap();
        let address = TransportAddr::Ip((Ipv4Addr::LOCALHOST, port.port()).into());
        let address = EndpointAddr::from_parts(other.endpoint.id(), [address]);
        let dialing = async {
            let connection = self.endpoint.connect(address, MEMBERS_ALPN).await.unwrap();
            let dialed = Record::read(&other.member).unwrap();
            self.this.dial(connection, &dialed).await.unwrap()
        };
        let accepting = async {
            let arrived = other.endpoint.accept().await.unwrap();
            let connection = arrived.accept().unwrap().await.unwrap();
            let known = |_| Some(Known::Member(other.meet(self)));
            other.this.accept(connection, known).await.unwrap().1
        };
        tokio::join!(dialing, accepting)
    }
}

/// Each end asks on both connections before either end holds them, and is answered after that.
#[tokio::test]
async fn requests_under_way_are_answered_in_whichever_order_two_connections_come_in() {
    let (one, other) = (End::new("one").await, End::new("other").await);
    for (swapped_at_one, swapped_at_other) in
        [(false, false), (false, true), (true, false), (true, true)]
    {
        let (dialed_by_one, accepted_by_other) = one.dial(&other).await;
        let (dialed_by_other, accepted_by_one) = other.dial(&one).await;
        let mut at_one = [dialed_by_one, accepted_by_one];
        let mut at_other = [accepted_by_other, dialed_by_other];
        if swapped_at_one {
            at_one.reverse();
        }
        if swapped_at_other {
            at_other.reverse();
        }

        let (queue, mut incoming) = mpsc::unbounded_channel();
        let ends = || at_one.iter().chain(&at_other).map(Admitted::connection);
        let serving = join_all(ends().map(|end| request::serve(NodeId::new(), end, &queue)));
        let asking = try_join_all(ends().map(|end| request::ask(end, b"asked")));
        let (mut serving, mut asking) = (pin!(serving), pin!(asking));
        let mut under_way = Vec::new();
        while under_way.len() < ends().count() {
            tokio::select! {
                Some(request) = incoming.recv() => under_way.push(request),
                _ = &mut serving => panic!("every connection closed"),
                asked = &mut asking => panic!("no one has answered: {asked:?}"),
            }
        }

        let (here, there) = (one.meet(&other), other.meet(&one));
        let held_here = at_one.iter().map(|admitted| here.hold(admitted.clone()));
        let held_there = at_other.iter().map(|admitted| there.hold(admitted.clone()));
        let mut holding = pin!(join_all(held_here.chain(held_there)));
        assert!(poll!(&mut holding).is_pending());
        for request in under_way {
            request.answer(b"answered".to_vec());
        }
        let answers = tokio::select! {
            answers = &mut asking => answers.unwrap(),
            _ = &mut serving => panic!("every connection closed"),
            _ = &mut holding => panic!("the pair is left with no connection"),
        };
        assert_eq!(answers, vec![b"answered"; 4]);
    }
}

/// A node that crashed and runs again dials anew, and could not say that the connection it dialed
/// before is gone. Of the one that the other end dialed, nothing says so: it stays.
#[tokio::test]
async fn a_connection_replaces_only_the_one_that_the_same_end_dialed_before() {
    let (one, other) = (End::new("one").await, End::new("other").await);
    let (_crashed, before) = one.dial(&other).await;
    let (dialed, _accepted) = other.dial(&one).await;
    let (_again, anew) = one.dial(&other).await;

    let there = other.meet(&one);
    let connections = [&before, &dialed, &anew];
    let mut holding = pin!(join_all(connections.map(|held| there.hold(held.clone()))));
    assert!(poll!(&mut holding).is_pending());
    let closed = connections.map(|held| held.connection().close_reason().is_some());
    assert_eq!(closed, [true, false, false]);
    assert!(there.connection().unwrap().is(&anew));
}
