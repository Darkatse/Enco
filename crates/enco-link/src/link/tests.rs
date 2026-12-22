//! What a pair of members is left with when both ends dial at once.
use super::{Known, MEMBERS_ALPN};
use crate::{
    admission::Admitted,
    binding::bound,
    endpoint,
    exchange::{ThisNode, read, write},
    identity::IdentityPair,
    install_crypto_provider,
    peer::Peer,
    record::Record,
    relay::PinnedRelays,
    route::Route,
};
use enco_core::{Addresses, Member, NodeId, SealingKey};
use enco_space::SPACE_VERSION;
use iroh::{Endpoint, EndpointAddr, TransportAddr};
use std::{net::Ipv4Addr, sync::Arc, time::Duration};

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
            sealing_key: SealingKey::new(format!("key of {name}")),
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
        Arc::new(Peer::new(self.this.node, record, addresses, Route::Dial))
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

#[tokio::test]
async fn both_ends_keep_the_same_connection_in_whichever_order_two_come_in() {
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

        let (here, there) = (one.meet(&other), other.meet(&one));
        let ([first, second], [first_there, second_there]) = (at_one.clone(), at_other.clone());
        let holding = async {
            tokio::join!(
                here.hold(first),
                here.hold(second),
                there.hold(first_there),
                there.hold(second_there),
            )
        };
        let is_open = |admitted: &Admitted| admitted.connection().close_reason().is_none();
        let settled = async {
            // Both ends of each connection are here, so one that is left has two open ends.
            let (kept, kept_there) = loop {
                let ends = at_one.iter().chain(&at_other);
                let open = ends.filter(|end| is_open(end)).count();
                if let (Ok(kept), Ok(kept_there)) = (here.connection(), there.connection())
                    && (open == 2 && is_open(&kept) && is_open(&kept_there))
                {
                    break (kept, kept_there);
                }
                tokio::time::sleep(Duration::from_millis(1)).await;
            };
            // One end dialed it and the other accepted it: it is one connection.
            assert_ne!(kept.connection().side(), kept_there.connection().side());
            let (mut send, _) = kept.connection().open_bi().await.unwrap();
            write(&mut send, b"kept").await.unwrap();
            let (_, mut recv) = kept_there.connection().accept_bi().await.unwrap();
            let mut said = [0; 4];
            read(&mut recv, &mut said).await.unwrap();
            assert_eq!(&said, b"kept");
        };
        let settled = tokio::time::timeout(Duration::from_secs(10), settled);
        tokio::select! {
            _ = holding => panic!("the pair is left with no connection"),
            settled = settled => settled.unwrap(),
        }
    }
}
