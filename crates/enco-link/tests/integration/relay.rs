//! The relays the members run: members that declare no address connect through one, also when one
//! of them is behind on the other's record, a node with a ticket joins through one while
//! outsiders are refused, a relay adds a way without taking the direct ones, and a relay this
//! node does not reach says at which layer it failed.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration tests fail by panicking"
)]
use crate::support::{
    Node, PATIENCE, SPACE, free_address, free_tcp_port, listed, until, within, without,
};
use chrono::{Duration, Utc};
use data_encoding::BASE64;
use enco_core::{Addresses, Member, Relay, RelayCertificate, RelayUrl};
use enco_host::{
    KnownNodes,
    link::{Link, LinkState, RelayFailure, RelayState},
    membership::{Relayed, Ticket, TicketSecret},
};
use enco_link::IrohLink;
use futures_util::future::join_all;
use rcgen::{CertificateParams, KeyPair, PKCS_ECDSA_P384_SHA384};
use rustls::{
    ServerConfig,
    crypto::{CryptoProvider, SupportedKxGroup, aws_lc_rs},
};
use rustls_pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use std::{net::Ipv4Addr, sync::Arc, time::Duration as StdDuration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    sync::watch,
};
use tokio_rustls::TlsAcceptor;

fn relay_url(port: u16) -> RelayUrl {
    format!("https://127.0.0.1:{port}").parse().unwrap()
}

/// How `link`'s node stands with the relay `member` runs, once that satisfies `reached`, which it
/// must within [`PATIENCE`].
async fn until_relay(
    link: &IrohLink,
    member: &Member,
    reached: impl Fn(&RelayState) -> bool,
) -> RelayState {
    let state = || link.relays().remove(&member.node);
    let waiting = async {
        loop {
            if let Some(reading) = state().filter(&reached) {
                return reading;
            }
            tokio::time::sleep(StdDuration::from_millis(20)).await;
        }
    };
    tokio::time::timeout(PATIENCE, waiting)
        .await
        .unwrap_or_else(|_| panic!("the relay state was not reached; it is {:?}", state()))
}

fn connected(state: &RelayState) -> bool {
    *state == RelayState::Connected
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_members_without_addresses_connect_through_a_relay_another_member_starts() {
    let mut vps = Node::new("vps", &[]);
    let laptop = Node::new("laptop", &[]);
    let phone = Node::new("phone", &[]);
    let (members, vps_members) =
        watch::channel(listed(&[&vps.member, &laptop.member, &phone.member]));
    let vps_link = vps.bind_following(SPACE, vps_members).await;
    let laptop_link = laptop.bind_following(SPACE, members.subscribe()).await;
    let phone_link = phone.bind_following(SPACE, members.subscribe()).await;
    let no_route = LinkState::Apart(enco_host::link::Apart::NoRoute);
    assert_eq!(laptop_link.states()[&phone.member.node], no_route);

    // The relay starts once the members' records declare it.
    let relay = vps_link
        .relay_record(relay_url(free_tcp_port()), None)
        .await
        .unwrap();
    vps.member.relay = Some(relay);
    members.send_replace(listed(&[&vps.member, &laptop.member, &phone.member]));
    for link in [&vps_link, &laptop_link, &phone_link] {
        until_relay(link, &vps.member, connected).await;
    }

    let linked = |state: &LinkState| *state == LinkState::Connected;
    until(&laptop_link, &phone.member, linked).await;
    until(&phone_link, &laptop.member, linked).await;
    let answering = async {
        let incoming = phone_link.incoming().await.unwrap();
        assert_eq!(incoming.request(), b"through the relay");
        incoming.answer(b"answered through it".to_vec());
    };
    let asking = laptop_link.request(phone.member.node, b"through the relay".to_vec());
    let (answer, ()) = within(async { tokio::join!(asking, answering) }).await;
    assert_eq!(answer.unwrap(), b"answered through it");

    // Once no record declares the relay, no link lists it.
    vps.member.relay = None;
    members.send_replace(listed(&[&vps.member, &laptop.member, &phone.member]));
    within(async {
        while [&vps_link, &laptop_link, &phone_link]
            .iter()
            .any(|link| !link.relays().is_empty())
        {
            tokio::time::sleep(StdDuration::from_millis(20)).await;
        }
    })
    .await;

    for link in [phone_link, laptop_link, vps_link] {
        link.close().await.unwrap();
    }
}

/// The first record a node issues of a relay creates the relay's key. Issued at once, the first few
/// are all of the one key the node keeps, so whichever of them it declares, it serves the relay.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_first_records_issued_at_once_are_of_one_key() {
    let vps = Node::new("vps", &[]);
    let link = vps.bind(SPACE, &[&vps.member]).await;
    let first = (0..8).map(|_| link.relay_record(relay_url(free_tcp_port()), None));
    for record in join_all(first).await {
        let record = record.unwrap();
        // A record of another key than the one kept would be issued anew.
        let again = link.relay_record(record.url.clone(), Some(&record)).await;
        assert_eq!(again.unwrap(), record);
    }
    link.close().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn of_two_relays_a_node_is_reached_through_one_and_reaches_the_other() {
    let mut first = Node::new("first", &[]);
    let mut second = Node::new("second", &[]);
    let laptop = Node::new("laptop", &[]);
    let listed_now =
        |first: &Node, second: &Node| listed(&[&first.member, &second.member, &laptop.member]);
    let (members, following) = watch::channel(listed_now(&first, &second));
    let first_link = first.bind_following(SPACE, following).await;
    let second_link = second.bind_following(SPACE, members.subscribe()).await;
    let laptop_link = laptop.bind_following(SPACE, members.subscribe()).await;
    first.member.relay = Some(
        first_link
            .relay_record(relay_url(free_tcp_port()), None)
            .await
            .unwrap(),
    );
    second.member.relay = Some(
        second_link
            .relay_record(relay_url(free_tcp_port()), None)
            .await
            .unwrap(),
    );
    members.send_replace(listed_now(&first, &second));

    // The endpoint holds a connection with one relay at a time, and may move to the other;
    // whichever it is not connected to is reachable, not left connecting.
    let usable = |state: Option<&RelayState>| {
        matches!(state, Some(RelayState::Connected | RelayState::Reachable))
    };
    let waiting = async {
        loop {
            let now = laptop_link.relays();
            if [&first.member, &second.member]
                .iter()
                .all(|member| usable(now.get(&member.node)))
            {
                return now;
            }
            tokio::time::sleep(StdDuration::from_millis(20)).await;
        }
    };
    let both = tokio::time::timeout(PATIENCE, waiting).await;
    let both = both.unwrap_or_else(|_| {
        panic!(
            "the relays are not both usable; they are {:?}, and their nodes do not serve {:?} and {:?}",
            laptop_link.relays(),
            first_link.unserved(&first.member),
            second_link.unserved(&second.member)
        )
    });
    let connected = both
        .values()
        .filter(|state| **state == RelayState::Connected);
    assert!(connected.count() <= 1, "{both:?}");

    for link in [laptop_link, second_link, first_link] {
        link.close().await.unwrap();
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_node_joins_through_a_relay_with_its_tickets_pass_and_outsiders_are_refused() {
    let mut vps = Node::new("vps", &[]);
    let laptop = Node::new("laptop", &[]);
    let phone = Node::new("phone", &[]);
    let outsider = Node::new("outsider", &[]);
    let (members, vps_members) = watch::channel(listed(&[&vps.member, &laptop.member]));
    let vps_link = vps.bind_following(SPACE, vps_members).await;
    let laptop_link = Arc::new(laptop.bind_following(SPACE, members.subscribe()).await);
    let relay = vps_link
        .relay_record(relay_url(free_tcp_port()), None)
        .await
        .unwrap();
    vps.member.relay = Some(relay.clone());
    members.send_replace(listed(&[&vps.member, &laptop.member]));
    until_relay(&vps_link, &vps.member, connected).await;
    until_relay(&laptop_link, &vps.member, connected).await;

    // An endpoint that is no member and holds no pass is refused.
    let outsider_link = outsider.bind(SPACE, &[&outsider.member, &vps.member]).await;
    let refused = |state: &RelayState| {
        matches!(
            state,
            RelayState::Unreached {
                failed: Some(RelayFailure::Refused { .. })
            }
        )
    };
    until_relay(&outsider_link, &vps.member, refused).await;
    outsider_link.close().await.unwrap();

    // The laptop declares no address and runs no relay, and issues a ticket through vps's relay.
    let pass = laptop_link.relay_pass(Utc::now() + Duration::minutes(10));
    let relayed = Relayed::new(vec![relay], pass);
    let ticket = Ticket::of(&laptop.member, relayed, TicketSecret::generate()).unwrap();
    let (answering, admitted) = (laptop_link.clone(), members.clone());
    let host = tokio::spawn(async move {
        let applicant = answering.applicant().await.unwrap();
        let mut now = KnownNodes::clone(&admitted.borrow());
        now.members.push(applicant.member().clone());
        let members = now.members.clone();
        admitted.send_replace(Arc::new(now));
        applicant.answer(Ok(members.into()));
    });

    let joining = IrohLink::join(&phone.files, SPACE, &ticket, &phone.member);
    let phone_link = within(joining).await.unwrap();
    let linked = |state: &LinkState| *state == LinkState::Connected;
    until(&phone_link, &laptop.member, linked).await;
    until(&laptop_link, &phone.member, linked).await;

    phone_link.close().await.unwrap();
    laptop_link.close().await.unwrap();
    drop(laptop_link);
    host.await.unwrap();
    vps_link.close().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_member_behind_on_a_record_connects_through_the_relay_both_know() {
    // The server founded the Space, so its identity is the smaller.
    let mut server = Node::new("server", &[]);
    let laptop = Node::new("laptop", &[]);
    assert!(server.member.node < laptop.member.node);
    let (members, following) = watch::channel(listed(&[&server.member, &laptop.member]));
    let server_link = server.bind_following(SPACE, following).await;
    let relay = server_link.relay_record(relay_url(free_tcp_port()), None);
    server.member.relay = Some(relay.await.unwrap());
    let before = listed(&[&server.member, &laptop.member]);

    // The server declares an address as well while the laptop is away, so the laptop comes back
    // with the record from before: only a connection can bring it the new one.
    server.member.addresses = Addresses::new([free_address()]).unwrap();
    members.send_replace(listed(&[&server.member, &laptop.member]));
    let (_, behind) = watch::channel(before);
    let laptop_link = laptop.bind_following(SPACE, behind).await;

    let linked = |state: &LinkState| *state == LinkState::Connected;
    until(&laptop_link, &server.member, linked).await;
    until(&server_link, &laptop.member, linked).await;

    laptop_link.close().await.unwrap();
    server_link.close().await.unwrap();
}

/// A node that closes tells the members so on the relay it serves itself: one that dialed it
/// through that relay learns it at once, long before the transport gives the connection up.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_node_that_closes_says_so_through_the_relay_it_serves() {
    let mut server = Node::new("server", &[]);
    let laptop = Node::new("laptop", &[]);
    let (nodes, following) = watch::channel(listed(&[&server.member, &laptop.member]));
    let server_link = server.bind_following(SPACE, following).await;
    let relay = server_link.relay_record(relay_url(free_tcp_port()), None);
    server.member.relay = Some(relay.await.unwrap());
    let members = [&server.member, &laptop.member];
    nodes.send_replace(listed(&members));
    let laptop_link = laptop.bind(SPACE, &members).await;
    let linked = |state: &LinkState| *state == LinkState::Connected;
    until(&laptop_link, &server.member, linked).await;
    until(&server_link, &laptop.member, linked).await;

    server_link.close().await.unwrap();
    let apart = until(&laptop_link, &server.member, |state| !linked(state));
    tokio::time::timeout(StdDuration::from_secs(10), apart)
        .await
        .unwrap();
    laptop_link.close().await.unwrap();
}

/// A node that was removed while it was away, and reaches the members through a relay alone, is
/// let through it and told by the member it reaches.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_removed_node_is_told_so_through_the_relay() {
    let mut server = Node::new("server", &[]);
    let laptop = Node::new("laptop", &[]);
    let (nodes, following) = watch::channel(listed(&[&server.member]));
    let server_link = server.bind_following(SPACE, following).await;
    let relay = server_link.relay_record(relay_url(free_tcp_port()), None);
    server.member.relay = Some(relay.await.unwrap());
    nodes.send_replace(without(&[&laptop.member], &[&server.member]));
    let laptop_link = laptop.bind(SPACE, &[&server.member, &laptop.member]).await;

    within(laptop_link.removed()).await;

    laptop_link.close().await.unwrap();
    server_link.close().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_relay_nobody_reaches_keeps_a_member_with_an_address_dialed_directly() {
    let address = free_address();
    let mut vps = Node::new("vps", &[address]);
    let laptop = Node::new("laptop", &[]);
    // A relay at a port nothing listens at, with a certificate no one serves.
    let (certificate, _) = self_signed();
    vps.member.relay = Some(Relay {
        url: relay_url(free_tcp_port()),
        certificate,
    });
    let members = [&vps.member, &laptop.member];
    let vps_link = vps.bind(SPACE, &members).await;
    let laptop_link = laptop.bind(SPACE, &members).await;

    // The laptop declares no address, so it dials vps directly whichever identity is smaller.
    let linked = |state: &LinkState| *state == LinkState::Connected;
    until(&laptop_link, &vps.member, linked).await;
    until(&vps_link, &laptop.member, linked).await;

    laptop_link.close().await.unwrap();
    vps_link.close().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_relay_not_reached_says_whether_tcp_tls_or_its_certificate_failed() {
    let client = Node::new("laptop", &[]);
    let mut remote = Node::new("remote", &[]);
    let (members, following) = watch::channel(listed(&[&client.member, &remote.member]));
    let link = client.bind_following(SPACE, following).await;
    let mut declare = |relay| {
        remote.member.relay = Some(relay);
        members.send_replace(listed(&[&client.member, &remote.member]));
        remote.member.clone()
    };
    let failed = |reached: fn(&RelayFailure) -> bool| {
        move |state: &RelayState| match state {
            RelayState::Unreached {
                failed: Some(failure),
            } => reached(failure),
            _ => false,
        }
    };

    // Nothing listens at the relay's port.
    let (certificate, _) = self_signed();
    let url = relay_url(free_tcp_port());
    let member = declare(Relay { url, certificate });
    let unreachable = failed(|failure| matches!(failure, RelayFailure::Unreachable { .. }));
    until_relay(&link, &member, unreachable).await;

    // What listens presents another certificate than the record's.
    let (certificate, _) = self_signed();
    let (_, served) = self_signed();
    let (port, serving) = tls_server(served, aws_lc_rs::kx_group::X25519MLKEM768).await;
    let member = declare(Relay {
        url: relay_url(port),
        certificate,
    });
    let another = failed(|failure| matches!(failure, RelayFailure::Certificate { .. }));
    until_relay(&link, &member, another).await;
    serving.abort();

    // What listens presents the record's certificate and takes no hybrid key exchange.
    let (certificate, served) = self_signed();
    let (port, serving) = tls_server(served, aws_lc_rs::kx_group::X25519).await;
    let member = declare(Relay {
        url: relay_url(port),
        certificate,
    });
    let handshake = failed(|failure| matches!(failure, RelayFailure::TlsHandshake { .. }));
    until_relay(&link, &member, handshake).await;
    serving.abort();

    link.close().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_relay_whose_tls_succeeds_says_why_the_connection_to_it_failed() {
    let laptop = Node::new("laptop", &[]);
    let mut remote = Node::new("remote", &[]);
    // What listens presents the record's certificate and takes the hybrid key exchange, and
    // answers the upgrade to a relay connection with an empty success.
    let (certificate, served) = self_signed();
    let (port, serving) = tls_server(served, aws_lc_rs::kx_group::X25519MLKEM768).await;
    remote.member.relay = Some(Relay {
        url: relay_url(port),
        certificate,
    });
    let link = laptop.bind(SPACE, &[&laptop.member, &remote.member]).await;

    // The endpoint takes it as the relay this node is reached through, and this node's own
    // handshake with it succeeds: why the endpoint's connection failed is said, not connecting.
    let failed = |state: &RelayState| {
        matches!(
            state,
            RelayState::Unreached {
                failed: Some(RelayFailure::Connection { .. })
            }
        )
    };
    until_relay(&link, &remote.member, failed).await;

    serving.abort();
    link.close().await.unwrap();
}

/// A self-signed certificate for 127.0.0.1: as a member's record declares it, and with its key
/// as a server presents it.
fn self_signed() -> (
    RelayCertificate,
    (CertificateDer<'static>, PrivateKeyDer<'static>),
) {
    let key = KeyPair::generate_for(&PKCS_ECDSA_P384_SHA384).unwrap();
    let params = CertificateParams::new(vec!["127.0.0.1".into()]).unwrap();
    let cert = params.self_signed(&key).unwrap();
    let der = CertificateDer::from(cert.der().to_vec());
    // The text a record keeps a relay's certificate as, which only the link reads.
    let text = format!("x509-der:{}", BASE64.encode(&der));
    let private = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.serialize_der()));
    (RelayCertificate::new(text), (der, private))
}

/// A TLS server on the loopback interface that presents `served` and offers only `group`, and
/// answers each request with an empty success, an upgrade to a relay connection too; its port.
async fn tls_server(
    (cert, key): (CertificateDer<'static>, PrivateKeyDer<'static>),
    group: &'static dyn SupportedKxGroup,
) -> (u16, tokio::task::JoinHandle<()>) {
    let provider = CryptoProvider {
        kx_groups: vec![group],
        ..aws_lc_rs::default_provider()
    };
    let config = ServerConfig::builder_with_provider(Arc::new(provider))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![cert], key)
        .unwrap();
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let acceptor = TlsAcceptor::from(Arc::new(config));
    let serving = tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let acceptor = acceptor.clone();
            tokio::spawn(async move {
                let Ok(mut stream) = acceptor.accept(stream).await else {
                    return;
                };
                // Every request is answered alike, so only the end of its head is looked for.
                let mut head = Vec::new();
                let mut byte = [0];
                while !head.ends_with(b"\r\n\r\n") && stream.read_exact(&mut byte).await.is_ok() {
                    head.push(byte[0]);
                }
                let answer = b"HTTP/1.1 200 OK\r\ncontent-length: 0\r\nconnection: close\r\n\r\n";
                let _ = stream.write_all(answer).await;
                let _ = stream.shutdown().await;
            });
        }
    });
    (port, serving)
}
