//! The link: its endpoint, and the tasks that dial the members this node reaches and accept the
//! ones that reach it.
use crate::{
    admission::{Admitted, ThisNode},
    key_exchange::hybrid_only,
    keys::Keys,
    peer::Peer,
    record::{InvalidRecord, Record},
    route::{Route, redial_delay, route},
};
use enco_core::{Addresses, Member, NodeId, NodeName};
use enco_host::link::{DialFailure, LinkStanding};
use enco_space::SpaceVersion;
use iroh::{
    Endpoint, EndpointAddr, SecretKey, TransportAddr,
    endpoint::{Builder, Incoming},
};
use std::{
    collections::BTreeMap,
    net::{Ipv4Addr, Ipv6Addr, SocketAddr},
    sync::Arc,
};
use tokio::{
    sync::Mutex,
    task::{JoinError, JoinSet},
};
use tokio_util::sync::CancellationToken;

/// The one protocol the link's endpoint speaks, in every Space version.
const ALPN: &[u8] = b"enco/link";

/// This node's link to the other members of its Space, over iroh.
///
/// It keeps one connection with each member it reaches or that reaches it, held only once each
/// end has proven to the other which member it is. Relays and address lookup are off: a member
/// is dialed at the addresses its record declares.
pub struct IrohLink {
    shared: Arc<Shared>,
    stop: CancellationToken,
    /// The task that accepts, and one task for each member this node dials.
    tasks: Mutex<JoinSet<()>>,
}

/// What the link's tasks share.
struct Shared {
    endpoint: Endpoint,
    this: ThisNode,
    /// The other members, by identity.
    peers: BTreeMap<NodeId, Arc<Peer>>,
}

/// Why a link did not bind.
#[derive(Debug, thiserror::Error)]
pub enum BindError {
    /// The member the keys belong to is not among the members the link was given.
    #[error("node {0} is not among the members of the Space")]
    NotAMember(NodeId),
    /// A member's record names a key the link cannot read.
    #[error("the record of member {name} cannot be used: {reason}")]
    Record {
        /// The member's name.
        name: NodeName,
        /// What in its record is unreadable.
        reason: InvalidRecord,
    },
    /// The endpoint could not be bound, for example because a declared port is in use.
    #[error("cannot bind the link's endpoint: {0}")]
    Endpoint(String),
}

/// A task of the link had panicked when the link was closed.
#[derive(Debug, thiserror::Error)]
#[error("a task of the link failed: {0}")]
pub struct CloseError(String);

impl IrohLink {
    /// Bind the link of the member that holds `keys` and speaks Space version `space`, among
    /// `members`, and start dialing the members it reaches.
    ///
    /// The endpoint listens on every interface, at the port the member's record declares in
    /// each address family, and at a port the system assigns in a family where it declares
    /// none. Fails when the member is not among `members`, when a record cannot be read, and
    /// when the endpoint does not bind.
    pub async fn bind(
        keys: Keys,
        space: SpaceVersion,
        members: impl IntoIterator<Item = Member>,
    ) -> Result<Self, BindError> {
        let Keys {
            node,
            identity,
            endpoint,
        } = keys;
        let members: Vec<_> = members.into_iter().collect();
        let own = members.iter().find(|member| member.node == node);
        let own = own.ok_or(BindError::NotAMember(node))?;
        let here = (node, !own.addresses.is_empty());
        let mut peers = BTreeMap::new();
        for member in members.iter().filter(|member| member.node != node) {
            let record = Record::read(member).map_err(|reason| BindError::Record {
                name: member.name.clone(),
                reason,
            })?;
            let route = route(here, (record.node, !record.addresses.is_empty()));
            peers.insert(record.node, Arc::new(Peer::new(record, route)));
        }
        let shared = Arc::new(Shared {
            endpoint: bound(endpoint, &own.addresses).await?,
            this: ThisNode {
                node,
                identity,
                space,
            },
            peers,
        });
        let stop = CancellationToken::new();
        let mut tasks = JoinSet::new();
        tasks.spawn(accept(shared.clone(), stop.clone()));
        for peer in shared.peers.values() {
            if peer.route == Route::Dial {
                tasks.spawn(dial(shared.clone(), peer.clone(), stop.clone()));
            }
        }
        Ok(Self {
            shared,
            stop,
            tasks: Mutex::new(tasks),
        })
    }

    /// How this node's link stands with each other member right now.
    pub fn standings(&self) -> BTreeMap<NodeId, LinkStanding> {
        self.shared
            .peers
            .iter()
            .map(|(node, peer)| (*node, peer.standing()))
            .collect()
    }

    /// Stop dialing and accepting, wait until every task of the link has ended, then close
    /// every connection and the endpoint.
    ///
    /// The ports it listened at are free again once this link is then dropped. Fails when a
    /// task had panicked; the endpoint is closed all the same.
    pub async fn close(&self) -> Result<(), CloseError> {
        self.stop.cancel();
        let mut tasks = self.tasks.lock().await;
        let mut panicked = None;
        while let Some(ended) = tasks.join_next().await {
            panicked = panicked.or(ended.err());
        }
        self.shared.endpoint.close().await;
        panicked.map_or(Ok(()), |error| Err(CloseError(error.to_string())))
    }
}

/// An endpoint addressed by `key` that speaks only [`ALPN`], agrees only on the hybrid key
/// exchange, and listens where a node that declares `addresses` is dialed.
async fn bound(key: SecretKey, addresses: &Addresses) -> Result<Endpoint, BindError> {
    // An empty builder has no relay and no address lookup.
    let mut builder = Builder::empty()
        .secret_key(key)
        .crypto_provider(hybrid_only())
        .alpns(vec![ALPN.to_vec()]);
    for socket in listening(addresses) {
        builder = builder
            .bind_addr(socket)
            .map_err(|error| BindError::Endpoint(format!("{error:#}")))?;
    }
    builder
        .bind()
        .await
        .map_err(|error| BindError::Endpoint(format!("{error:#}")))
}

/// The sockets a node that declares `addresses` binds: every interface, at the port it declares
/// in each address family.
///
/// A family in which it declares none is left to the endpoint, which takes a port the system
/// assigns.
fn listening(addresses: &Addresses) -> impl Iterator<Item = SocketAddr> {
    let v4 = addresses
        .ipv4_port()
        .map(|port| (Ipv4Addr::UNSPECIFIED, port).into());
    let v6 = addresses
        .ipv6_port()
        .map(|port| (Ipv6Addr::UNSPECIFIED, port).into());
    v4.into_iter().chain(v6)
}

/// Accept connections until `stop`, each in a task of its own, and wait for those tasks.
///
/// A task that panics leaves the others running. This task takes up the first such panic once
/// all have ended, so that closing the link reports it.
async fn accept(shared: Arc<Shared>, stop: CancellationToken) {
    let mut receiving = JoinSet::new();
    let mut panicked = None;
    let mut ended = |ended: Result<(), JoinError>| {
        let panic = ended.err().and_then(|error| error.try_into_panic().ok());
        panicked = panicked.take().or(panic);
    };
    loop {
        tokio::select! {
            () = stop.cancelled() => break,
            incoming = shared.endpoint.accept() => {
                let Some(incoming) = incoming else { break };
                receiving.spawn(receive(shared.clone(), incoming, stop.clone()));
            }
            Some(task) = receiving.join_next() => ended(task),
        }
    }
    while let Some(task) = receiving.join_next().await {
        ended(task);
    }
    if let Some(panic) = panicked {
        std::panic::resume_unwind(panic);
    }
}

/// Complete the handshake of `incoming` and hold its exchange; when the other end proved to be
/// a member, hold the connection until it closes or `stop`.
async fn receive(shared: Arc<Shared>, incoming: Incoming, stop: CancellationToken) {
    let received = async {
        let connection = match incoming.accept() {
            Ok(accepting) => accepting.await.map_err(|error| format!("{error:#}")),
            Err(error) => Err(error.to_string()),
        };
        let connection = match connection {
            Ok(connection) => connection,
            Err(error) => {
                tracing::debug!(%error, "an incoming connection did not complete its handshake");
                return;
            }
        };
        let member = |node| shared.peers.get(&node).map(Arc::as_ref);
        match shared.this.accept(connection, member).await {
            Ok((peer, admitted)) => peer.hold(admitted).await,
            Err(failure) => tracing::info!(?failure, "an incoming connection was not admitted"),
        }
    };
    stop.run_until_cancelled(received).await;
}

/// Keep a connection with `peer`, which this node dials, until `stop`.
///
/// It dials whenever none is held, whichever end dialed the one that was, and waits longer
/// after each attempt that fails.
async fn dial(shared: Arc<Shared>, peer: Arc<Peer>, stop: CancellationToken) {
    let dialing = async {
        let mut failed = 0;
        loop {
            peer.apart().await;
            match shared.attempt(&peer).await {
                Ok(admitted) => {
                    failed = 0;
                    peer.hold(admitted).await;
                }
                Err(failure) => {
                    failed += 1;
                    peer.failed(failure);
                    tokio::time::sleep(redial_delay(failed)).await;
                }
            }
        }
    };
    stop.run_until_cancelled(dialing).await;
}

impl Shared {
    /// Dial `peer` at the addresses its record declares, and hold the exchange with it.
    async fn attempt(&self, peer: &Peer) -> Result<Admitted, DialFailure> {
        let addresses = peer.record.addresses.iter().map(TransportAddr::Ip);
        let address = EndpointAddr::from_parts(peer.record.endpoint, addresses);
        let connection = self
            .endpoint
            .connect(address, ALPN)
            .await
            .map_err(|error| DialFailure::NoConnection {
                reason: format!("{error:#}"),
            })?;
        self.this.dial(connection, &peer.record).await
    }
}
