//! The link: its endpoint, and the tasks that dial the members this node reaches, accept the
//! ones that reach it, and carry requests on the connections held.
//!
//! The endpoint also hears nodes that are not members yet and ask to join with a ticket; those
//! it hands to the host, and their answers go back on the connections they dialed.
use crate::{
    admission::Admitted,
    exchange::ThisNode,
    joining::{Applicants, JOIN_ALPN},
    key_exchange::hybrid_only,
    keys::Keys,
    peer::Peer,
    record::{InvalidRecord, Record},
    request::{self, Queue},
    route::{End, Route, redial_delay, route},
};
use async_trait::async_trait;
use enco_core::{Addresses, Member, NodeId};
use enco_host::{
    link::{Apart, DialFailure, Incoming, Link, LinkState, Unreached},
    membership::Applicant,
};
use enco_space::SpaceVersion;
use iroh::{
    Endpoint, EndpointAddr, EndpointId, SecretKey, TransportAddr,
    endpoint::{Builder, Incoming as Arriving},
};
use std::{
    any::Any,
    collections::BTreeMap,
    net::{Ipv4Addr, Ipv6Addr, SocketAddr},
    sync::{Arc, PoisonError, RwLock, RwLockReadGuard},
};
use tokio::{
    sync::{Mutex, mpsc, watch},
    task::JoinSet,
};
use tokio_util::sync::CancellationToken;

/// The protocol with which members of the Space reach one another, in every Space version.
const MEMBERS_ALPN: &[u8] = b"enco/link";

/// This node's link to the other members of its Space, over iroh.
///
/// It keeps one connection with each member it reaches or that reaches it, held only once each
/// end has proven to the other which member it is, and carries requests on it both ways. Relays
/// and address lookup are off: a member is dialed at the addresses its record declares.
pub struct IrohLink {
    shared: Arc<Shared>,
    /// The requests members sent, for the host to answer.
    incoming: Mutex<mpsc::UnboundedReceiver<Incoming>>,
    /// The nodes that ask to join with a ticket, for the host to answer.
    applicants: Mutex<mpsc::UnboundedReceiver<Applicant>>,
    stop: CancellationToken,
    /// The task that accepts, and the one that follows the members and dials them.
    tasks: Mutex<JoinSet<()>>,
}

/// What the link's tasks share.
struct Shared {
    endpoint: Endpoint,
    this: ThisNode,
    /// This end of every pair: this node, and whether it declares an address.
    here: End,
    /// The other members the link has met, by identity. A member is added when it joins the
    /// Space.
    peers: RwLock<BTreeMap<NodeId, Met>>,
    requests: Queue,
    applicants: Applicants,
}

/// What the link made of another member's record: the peer it links to, or why the record
/// cannot be read.
type Met = Result<Arc<Peer>, InvalidRecord>;

/// Why a link did not bind.
#[derive(Debug, thiserror::Error)]
pub enum BindError {
    /// The member the keys belong to is not among the members the link was given.
    #[error("node {0} is not among the members of the Space")]
    NotAMember(NodeId),
    /// The endpoint could not be bound, for example because a declared port is in use.
    #[error("cannot bind the link's endpoint: {0}")]
    Endpoint(String),
}

/// A task of the link had panicked when the link was closed.
#[derive(Debug, thiserror::Error)]
#[error("a task of the link failed: {0}")]
pub struct CloseError(String);

impl IrohLink {
    /// Bind the link of the member that holds `keys` and speaks Space version `space`, and
    /// start dialing the members it reaches among `members`.
    ///
    /// The endpoint listens on every interface, at the port the member's record declares in
    /// each address family, and at a port the system assigns in a family where it declares
    /// none. Fails when the member is not among `members` as they are now, and when the endpoint
    /// does not bind.
    ///
    /// The link goes on following `members`: a member that joins later is linked as `members`
    /// comes to hold it. A member whose record the link cannot read is not linked, whenever the
    /// link meets it; [`IrohLink::states`] says why in place of how the link stands with it.
    pub async fn bind(
        keys: Keys,
        space: SpaceVersion,
        members: watch::Receiver<Arc<[Member]>>,
    ) -> Result<Self, BindError> {
        let node = keys.node;
        let now = members.borrow().clone();
        let own = now.iter().find(|member| member.node == node);
        let own = own.ok_or(BindError::NotAMember(node))?.clone();
        let Keys {
            node,
            identity,
            endpoint,
        } = keys;
        let endpoint = bound(endpoint, &own.addresses).await?;
        let this = ThisNode {
            node,
            identity,
            space,
        };
        Ok(Self::start(this, endpoint, &own, members))
    }

    /// Build the link of the node whose record is `own` over `endpoint`, following `members`.
    pub(crate) fn start(
        this: ThisNode,
        endpoint: Endpoint,
        own: &Member,
        mut members: watch::Receiver<Arc<[Member]>>,
    ) -> Self {
        let here = (this.node, !own.addresses.is_empty());
        let (requests, incoming) = mpsc::unbounded_channel();
        let (applicants, applying) = mpsc::unbounded_channel();
        let shared = Arc::new(Shared {
            endpoint,
            this,
            here,
            peers: RwLock::new(BTreeMap::new()),
            requests,
            applicants,
        });
        let met = shared.meet(&members.borrow_and_update());
        let stop = CancellationToken::new();
        let mut tasks = JoinSet::new();
        tasks.spawn(accept(shared.clone(), stop.clone()));
        tasks.spawn(reach(shared.clone(), members, met, stop.clone()));
        Self {
            shared,
            incoming: Mutex::new(incoming),
            applicants: Mutex::new(applying),
            stop,
            tasks: Mutex::new(tasks),
        }
    }

    /// Stop dialing and accepting, wait until every task of the link has ended, then close
    /// every connection and the endpoint.
    ///
    /// The link keeps the ports it listened at until it is dropped, and the system has them back
    /// a moment after that: a caller that binds them again in the same process must wait for it.
    /// Fails when a task had panicked; the endpoint is closed all the same.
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

#[async_trait]
impl Link for IrohLink {
    async fn request(&self, member: NodeId, request: Vec<u8>) -> Result<Vec<u8>, Unreached> {
        // One read of what the peer holds decides whether anything is sent.
        let held = self.shared.connection(member).map_err(Unreached::Apart)?;
        request::ask(held.connection(), &request)
            .await
            .map_err(|error| Unreached::Unanswered {
                reason: error.to_string(),
            })
    }

    async fn incoming(&self) -> Option<Incoming> {
        let mut incoming = self.incoming.lock().await;
        self.stop
            .run_until_cancelled(incoming.recv())
            .await
            .flatten()
    }

    async fn applicant(&self) -> Option<Applicant> {
        let mut applicants = self.applicants.lock().await;
        self.stop
            .run_until_cancelled(applicants.recv())
            .await
            .flatten()
    }

    fn states(&self) -> BTreeMap<NodeId, LinkState> {
        self.shared
            .peers()
            .iter()
            .map(|(node, met)| {
                let state = match met {
                    Ok(peer) => peer.state(),
                    Err(invalid) => Apart::InvalidRecord {
                        reason: invalid.to_string(),
                    }
                    .into(),
                };
                (*node, state)
            })
            .collect()
    }
}

impl Peer {
    /// The other member whose record is `member`, as the node at `here` reaches it.
    fn read(here: End, member: &Member) -> Result<Self, InvalidRecord> {
        let record = Record::read(member)?;
        let route = route(here, (record.node, !record.addresses.is_empty()));
        Ok(Self::new(record, route))
    }
}

/// An endpoint addressed by `key` that speaks both protocols, agrees only on the hybrid key
/// exchange, and listens where a node that declares `addresses` is dialed.
pub(crate) async fn bound(key: SecretKey, addresses: &Addresses) -> Result<Endpoint, BindError> {
    // An empty builder has no relay and no address lookup.
    let mut builder = Builder::empty()
        .secret_key(key)
        .crypto_provider(hybrid_only())
        .alpns(vec![MEMBERS_ALPN.to_vec(), JOIN_ALPN.to_vec()]);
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

/// Tasks of the link that each end by themselves once the link stops, and the first panic among
/// them.
#[derive(Default)]
struct Supervised {
    running: JoinSet<()>,
    panicked: Option<Box<dyn Any + Send>>,
}

impl Supervised {
    fn spawn(&mut self, task: impl Future<Output = ()> + Send + 'static) {
        self.running.spawn(task);
    }

    /// Wait until one of the tasks has ended; none when none is running.
    ///
    /// A task that panics leaves the others running.
    async fn ended(&mut self) -> Option<()> {
        let ended = self.running.join_next().await?;
        let panic = ended.err().and_then(|error| error.try_into_panic().ok());
        self.panicked = self.panicked.take().or(panic);
        Some(())
    }

    /// Wait for `stop`, then until every task has ended; a panic among them is raised again, so
    /// that closing the link reports it.
    async fn finish(mut self, stop: &CancellationToken) {
        stop.cancelled().await;
        while self.ended().await.is_some() {}
        if let Some(panic) = self.panicked {
            std::panic::resume_unwind(panic);
        }
    }
}

/// Accept connections until `stop`, each in a task of its own.
async fn accept(shared: Arc<Shared>, stop: CancellationToken) {
    let mut receiving = Supervised::default();
    loop {
        tokio::select! {
            () = stop.cancelled() => break,
            arrived = shared.endpoint.accept() => {
                let Some(arrived) = arrived else { break };
                receiving.spawn(receive(shared.clone(), arrived, stop.clone()));
            }
            Some(()) = receiving.ended() => {}
        }
    }
    receiving.finish(&stop).await;
}

/// Complete the handshake of `arrived` and hold its exchange; when the other end proved to be
/// a member, keep the connection until it closes or `stop`.
async fn receive(shared: Arc<Shared>, arrived: Arriving, stop: CancellationToken) {
    let received = async {
        let connection = match arrived.accept() {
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
        match connection.alpn() {
            JOIN_ALPN => {
                let result = shared.this.hear(&connection, &shared.applicants).await;
                if let Err(failure) = result {
                    tracing::info!(?failure, "a node that asked to join was not answered");
                }
            }
            _ => {
                // The handshake has proven the dialer's endpoint key, so a failed attempt is
                // recorded on the member whose record names it, whichever end dialed.
                let endpoint = connection.remote_id();
                let member = |node| shared.peer(node);
                match shared.this.accept(connection, member).await {
                    Ok((peer, admitted)) => shared.keep(&peer, admitted).await,
                    Err(failure) => {
                        if let Some(peer) = shared.peer_keyed(endpoint) {
                            peer.failed(failure.clone());
                        }
                        tracing::info!(?failure, "an incoming connection was not admitted");
                    }
                }
            }
        }
    };
    stop.run_until_cancelled(received).await;
}

/// Dial the members this node reaches until `stop`, each in a task of its own.
///
/// These are `met`, the ones the link came to know as it bound, and each that joins the Space
/// as `members` comes to hold it.
async fn reach(
    shared: Arc<Shared>,
    mut members: watch::Receiver<Arc<[Member]>>,
    mut met: Vec<Arc<Peer>>,
    stop: CancellationToken,
) {
    let mut dialing = Supervised::default();
    loop {
        for peer in met.drain(..).filter(|peer| peer.route == Route::Dial) {
            dialing.spawn(dial(shared.clone(), peer, stop.clone()));
        }
        tokio::select! {
            () = stop.cancelled() => break,
            changed = members.changed() => {
                // Without the members' source there is no one further to meet.
                if changed.is_err() {
                    break;
                }
                met = shared.meet(&members.borrow_and_update());
            }
            Some(()) = dialing.ended() => {}
        }
    }
    dialing.finish(&stop).await;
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
                    shared.keep(&peer, admitted).await;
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
    fn peers(&self) -> RwLockReadGuard<'_, BTreeMap<NodeId, Met>> {
        self.peers.read().unwrap_or_else(PoisonError::into_inner)
    }

    /// The connection held with `node`, or how this link stands apart from it; none when the
    /// link has not met `node` yet.
    fn connection(&self, node: NodeId) -> Result<Admitted, Option<Apart>> {
        match self.peers().get(&node) {
            Some(Ok(peer)) => peer.connection().map_err(Some),
            Some(Err(invalid)) => Err(Some(Apart::InvalidRecord {
                reason: invalid.to_string(),
            })),
            None => Err(None),
        }
    }

    /// The other member `node`, when the link links to it.
    fn peer(&self, node: NodeId) -> Option<Arc<Peer>> {
        self.peers()
            .get(&node)
            .and_then(|met| met.as_ref().ok())
            .cloned()
    }

    /// The other member whose record names the endpoint key `endpoint`, when one does.
    fn peer_keyed(&self, endpoint: EndpointId) -> Option<Arc<Peer>> {
        self.peers()
            .values()
            .filter_map(|met| met.as_ref().ok())
            .find(|peer| peer.record.endpoint == endpoint)
            .cloned()
    }

    /// Come to know each of `members` the link does not know yet; those it then links to.
    ///
    /// A member's record is read once, here, whether the link is bound with the member or the
    /// member joins while it runs. One whose record cannot be read is reported and not linked:
    /// what stands for it is why.
    fn meet(&self, members: &[Member]) -> Vec<Arc<Peer>> {
        let mut peers = self.peers.write().unwrap_or_else(PoisonError::into_inner);
        let mut met = Vec::new();
        for member in members {
            if member.node == self.this.node || peers.contains_key(&member.node) {
                continue;
            }
            let read = Peer::read(self.here, member).map(Arc::new);
            match &read {
                Ok(peer) => met.push(peer.clone()),
                Err(invalid) => {
                    tracing::error!(name = %member.name, %invalid, "a member of the Space is not linked");
                }
            }
            peers.insert(member.node, read);
        }
        met
    }

    /// Dial `peer` at the addresses its record declares, and hold the exchange with it.
    async fn attempt(&self, peer: &Peer) -> Result<Admitted, DialFailure> {
        let addresses = peer.record.addresses.iter().map(TransportAddr::Ip);
        let address = EndpointAddr::from_parts(peer.record.endpoint, addresses);
        let connection = self
            .endpoint
            .connect(address, MEMBERS_ALPN)
            .await
            .map_err(|error| DialFailure::NoConnection {
                reason: format!("{error:#}"),
            })?;
        self.this.dial(connection, &peer.record).await
    }

    /// Hold `admitted`, a connection with `peer`, until it closes, and answer the requests the
    /// member sends on it meanwhile.
    async fn keep(&self, peer: &Peer, admitted: Admitted) {
        let connection = admitted.connection().clone();
        tokio::join!(
            peer.hold(admitted),
            request::serve(&connection, &self.requests)
        );
    }
}
