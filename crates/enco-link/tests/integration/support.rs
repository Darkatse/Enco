//! Nodes with real keys in temporary directories, and the nodes of a Space listed by hand.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "test support fails the test by panicking"
)]
use enco_core::{Addresses, EndpointId, Member, MemberKind, NodeId, SealingKey};
use enco_host::{
    KnownNodes,
    link::{Apart, Link, LinkState},
};
use enco_link::{IrohLink, KeyFiles, Keys};
use enco_space::SPACE_VERSION;
use enco_space::SpaceVersion;
use iroh::{Endpoint, endpoint::Builder};
use rustls::crypto::{CryptoProvider, SupportedKxGroup, aws_lc_rs};
use std::{
    net::{Ipv4Addr, SocketAddr, TcpListener, UdpSocket},
    sync::{
        Arc,
        atomic::{AtomicU16, Ordering},
    },
    time::Duration,
};
use tokio::sync::watch;

/// The protocol the link's endpoint speaks, as a peer that is not a link names it.
pub const ALPN: &[u8] = b"enco/link";

/// A bare iroh endpoint on the loopback interface whose only key-exchange group is `group`: a
/// peer that is no link, and does only what a test has it do.
pub async fn bare(group: &'static dyn SupportedKxGroup) -> Endpoint {
    let provider = CryptoProvider {
        kx_groups: vec![group],
        ..aws_lc_rs::default_provider()
    };
    Builder::empty()
        .crypto_provider(Arc::new(provider))
        .alpns(vec![ALPN.to_vec()])
        .bind_addr("127.0.0.1:0")
        .unwrap()
        .bind()
        .await
        .unwrap()
}

/// The record of a member that `peer` stands in for: at its address, addressed by its key.
pub fn record_of(peer: &Endpoint) -> Member {
    let bound = peer.bound_sockets();
    let address = *bound.iter().find(|socket| socket.is_ipv4()).unwrap();
    Member {
        endpoint: EndpointId::new(peer.id().to_string()),
        addresses: Addresses::new([address]).unwrap(),
        ..Node::new("vps", &[]).member
    }
}

/// The longest a test waits for what the links bring about by themselves.
///
/// An endpoint takes up to 10 s to look for the relay it is reached through. When that finds none,
/// it looks again only 20 to 26 s later, and may then wait up to 32 s more before it next tries to
/// connect there. The bound lets a test on a busy machine see that second try.
pub const PATIENCE: Duration = Duration::from_secs(90);

/// What `step` gives, which it must within [`PATIENCE`].
pub async fn within<T>(step: impl Future<Output = T>) -> T {
    tokio::time::timeout(PATIENCE, step).await.unwrap()
}

/// The Space version the nodes of these tests speak unless a test gives another.
pub const SPACE: SpaceVersion = SPACE_VERSION;

/// A node with its keys for the link, and the record its Space would hold of it.
pub struct Node {
    pub member: Member,
    pub files: KeyFiles,
    _keys: tempfile::TempDir,
}

impl Node {
    /// A new node named `name` that declares `addresses`, with keys created as founding creates
    /// them.
    pub fn new(name: &str, addresses: &[SocketAddr]) -> Self {
        // A test makes its nodes before anything else, so the process's TLS default is
        // installed here, as the application installs it when it starts.
        enco_link::install_crypto_provider();
        let keys = tempfile::tempdir().unwrap();
        let files = KeyFiles {
            identity: keys.path().join("identity.key"),
            endpoint: keys.path().join("endpoint.key"),
            relay: keys.path().join("relay.key"),
        };
        let public = Keys::ensure(&files).unwrap();
        let member = Member {
            node: NodeId::new(),
            name: name.parse().unwrap(),
            kind: MemberKind::full(SealingKey::new(format!("key of {name}"))),
            identity_key: public.identity_key,
            endpoint: public.endpoint,
            addresses: Addresses::new(addresses.iter().copied()).unwrap(),
            relay: None,
        };
        Self {
            member,
            files,
            _keys: keys,
        }
    }

    /// Bind this node's link among `members`, speaking Space version `space`.
    pub async fn bind(&self, space: SpaceVersion, members: &[&Member]) -> IrohLink {
        let (_, nodes) = watch::channel(listed(members));
        self.bind_following(space, nodes).await
    }

    /// Bind this node's link among `nodes` as they are and come to be, speaking Space version
    /// `space`.
    pub async fn bind_following(
        &self,
        space: SpaceVersion,
        nodes: watch::Receiver<Arc<KnownNodes>>,
    ) -> IrohLink {
        let keys = Keys::open(&self.files, &self.member).unwrap();
        IrohLink::bind(keys, space, nodes).await.unwrap()
    }
}

/// `members` as a store publishes them, when no node was removed.
pub fn listed(members: &[&Member]) -> Arc<KnownNodes> {
    without(&[], members)
}

/// `members` as a store publishes them once the nodes `removed` were removed.
pub fn without(removed: &[&Member], members: &[&Member]) -> Arc<KnownNodes> {
    let records = |nodes: &[&Member]| nodes.iter().copied().cloned().collect();
    Arc::new(KnownNodes {
        members: records(members),
        removed: records(removed),
        ..KnownNodes::default()
    })
}

/// A loopback address for a node to declare, at a UDP port that is free and stays free until
/// the node binds it.
pub fn free_address() -> SocketAddr {
    let free = |port| UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port)).is_ok();
    (Ipv4Addr::LOCALHOST, free_port(free)).into()
}

/// A TCP port for a relay to listen at, free and staying free until the relay binds it.
pub fn free_tcp_port() -> u16 {
    free_port(|port| TcpListener::bind((Ipv4Addr::UNSPECIFIED, port)).is_ok())
}

/// A port that `free` finds free, which stays free until whoever asked binds it.
///
/// The ports lie below the range the system assigns from, and each is handed out once. So no
/// socket that asks the system for a port, in this process or another, takes one in between.
fn free_port(free: impl Fn(u16) -> bool) -> u16 {
    static HANDED_OUT: AtomicU16 = AtomicU16::new(0);
    // Processes that run at once start apart.
    let start = u16::try_from(std::process::id() % 100).unwrap() * 100;
    loop {
        let port = 20_000 + (start + HANDED_OUT.fetch_add(1, Ordering::Relaxed)) % 10_000;
        if free(port) {
            return port;
        }
    }
}

/// Wait until the port of `address`, which a link dropped in this process listened at, is
/// free again.
///
/// The system has such a port back a moment after the drop; a node that restarts is another
/// process, which finds the port free. A test that binds a node again at its address stays
/// in one process, so it waits here for what the restarted process would find.
pub async fn released(address: SocketAddr) {
    let free = || UdpSocket::bind((Ipv4Addr::UNSPECIFIED, address.port())).is_ok();
    let waiting = async {
        while !free() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    within(waiting).await;
}

/// How `link`'s node stands with `member`, once the link knows the member and that satisfies
/// `reached`.
///
/// A link shows how it stands only as it is read, which is how status reads it; so this reads
/// it again until that state is reached, within [`PATIENCE`].
pub async fn until(
    link: &IrohLink,
    member: &Member,
    reached: impl Fn(&LinkState) -> bool,
) -> LinkState {
    let state = || link.states().remove(&member.node);
    let waiting = async {
        loop {
            if let Some(reading) = state().filter(&reached) {
                return reading;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    tokio::time::timeout(PATIENCE, waiting)
        .await
        .unwrap_or_else(|_| panic!("the state was not reached; it is {:?}", state()))
}

/// How `link`'s node stands with `member`, once the first attempt to dial it has failed.
pub async fn until_failed(link: &IrohLink, member: &Member) -> LinkState {
    let failed =
        |link: &LinkState| matches!(link, LinkState::Apart(Apart::Dialing { failed: Some(_) }));
    until(link, member, failed).await
}
