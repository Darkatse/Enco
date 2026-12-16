//! The link's endpoint completes a handshake only with a peer that offers the hybrid group.
//!
//! The peers here are bare iroh endpoints. One that offers the hybrid group completes the
//! handshake in each direction, which shows that nothing but the group keeps the other out.
use crate::support::{ALPN, Node, SPACE, bare, free_address, record_of, until_failed, within};
use iroh::{
    Endpoint, EndpointAddr, TransportAddr,
    endpoint::{ConnectError, ConnectingError, Connection},
};
use rustls::crypto::aws_lc_rs;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_classical_peer_that_dials_the_link_completes_no_handshake() {
    let member = Node::new("vps", &[free_address()]);
    let link = member.bind(SPACE, &[&member.member]).await;
    let dialed = |peer: Endpoint| {
        let id = member.member.endpoint.as_str().parse().unwrap();
        let addresses = member.member.addresses.iter().map(TransportAddr::Ip);
        let address = EndpointAddr::from_parts(id, addresses);
        async move {
            let connected: Result<Connection, ConnectError> =
                within(peer.connect(address, ALPN)).await;
            peer.close().await;
            connected
        }
    };
    dialed(bare(aws_lc_rs::kx_group::X25519MLKEM768).await)
        .await
        .unwrap();
    dialed(bare(aws_lc_rs::kx_group::X25519).await)
        .await
        .unwrap_err();
    link.close().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_classical_peer_that_the_link_dials_completes_no_handshake() {
    // The link dials the peer as a member: the record of one, at the peer's address and key.
    let accepted = async |peer: Endpoint| {
        let dialer = Node::new("laptop", &[]);
        let recorded = record_of(&peer);
        let link = dialer.bind(SPACE, &[&dialer.member, &recorded]).await;
        let handshake: Result<Connection, ConnectingError> =
            within(async { peer.accept().await.unwrap().accept().unwrap().await }).await;
        // The peer says nothing more, so the link's attempt fails either way.
        peer.close().await;
        until_failed(&link, &recorded).await;
        link.close().await.unwrap();
        handshake
    };
    accepted(bare(aws_lc_rs::kx_group::X25519MLKEM768).await)
        .await
        .unwrap();
    accepted(bare(aws_lc_rs::kx_group::X25519).await)
        .await
        .unwrap_err();
}
