//! The link: its endpoint, and the tasks that carry requests between this node and the members.
//!
//! One task takes up the members' records and has each member dialed that this node knows a way
//! to, one accepts the members that dial it, and the connections held carry the requests both
//! ways.
//!
//! The endpoint also hears nodes that are not members yet and ask to join with a ticket; those
//! it hands to the host, and their answers go back on the connections they dialed.
mod tasks;
#[cfg(test)]
mod tests;

use crate::{
    admission::Admitted,
    binding::{BindError, BoundPorts, bound},
    exchange::ThisNode,
    joining::Applicants,
    keys::Keys,
    peer::Peer,
    record::{InvalidRecord, Record},
    relay::{MemberRelay, PinnedRelays, RelayAccess, pass, relay_record},
    request::{self, Queue},
};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use enco_core::{Member, NodeId, Relay, RelayUrl};
use enco_host::{
    KnownNodes,
    link::{
        Apart, DialFailure, Incoming, Link, LinkState, NotServed, RelayCertError, RelayState,
        Unreached, Unserved,
    },
    membership::{Applicant, RelayPass},
};
use enco_space::SpaceVersion;
use iroh::{Endpoint, EndpointAddr, EndpointId, TransportAddr, Watcher as _};
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{Arc, PoisonError, RwLock, RwLockReadGuard},
};
use tasks::{Aligner, accept};
use tokio::{
    sync::{Mutex, mpsc, watch},
    task::JoinSet,
};
use tokio_util::sync::CancellationToken;

/// The protocol with which members of the Space reach one another, in every Space version.
pub(crate) const MEMBERS_ALPN: &[u8] = b"enco/link";

/// This node's link to the other members of its Space, over iroh.
///
/// It keeps connected with each member it reaches or that reaches it. A connection is held only
/// once each end has proven to the other which member it is, and carries requests both ways; when
/// both ends dialed at once the two hold one from each. A member is dialed at the addresses its
/// record declares and through the relays the members' records declare; public relays and address
/// lookup are off.
pub struct IrohLink {
    shared: Arc<Shared>,
    /// The requests members sent, for the host to answer.
    incoming: Mutex<mpsc::UnboundedReceiver<Incoming>>,
    /// The nodes that ask to join with a ticket, for the host to answer.
    applicants: Mutex<mpsc::UnboundedReceiver<Applicant>>,
    stop: CancellationToken,
    /// The task that accepts, and the one that takes up the members' records.
    tasks: Mutex<JoinSet<()>>,
}

/// What the link's tasks share.
///
/// The aligning task is the one writer of what follows the nodes' records: the relays, what this
/// node serves, the pinned relays, whom its relay lets through, and the nodes met.
struct Shared {
    endpoint: Endpoint,
    this: ThisNode,
    /// The ports the endpoint listens at until it closes.
    bound: BoundPorts,
    /// Where the key of the relay this node runs is kept, or is to be.
    relay_file: PathBuf,
    /// The relays the endpoint reaches, each pinned to the certificate its record declares.
    pinned: PinnedRelays,
    /// Whom the relay this node serves lets through.
    access: Arc<RelayAccess>,
    /// The relays the members' records declare, by the member that runs each.
    relays: RwLock<BTreeMap<NodeId, MemberRelay>>,
    /// The relay this node's record declares, and why this node does not serve it when it does
    /// not.
    serving: RwLock<Option<(Relay, Option<NotServed>)>>,
    /// The other nodes the link has met, by identity. A node is added when it joins the Space,
    /// and stays once it is removed.
    met: RwLock<BTreeMap<NodeId, Met>>,
    /// Cancelled once a member told this node that it was removed from the Space.
    removed: CancellationToken,
    /// Cancelled once the endpoint has closed, until when the relay this node serves is to run.
    closed: CancellationToken,
    requests: Queue,
    applicants: Applicants,
}

/// What the link made of another node's record: the node, which can then prove itself, or why the
/// record cannot be read.
type Met = Result<Known, InvalidRecord>;

/// Another node whose record the link has read.
#[derive(Clone)]
enum Known {
    /// The node is a member, and the link links to it.
    Member(Arc<Peer>),
    /// The node was removed from the Space: it is told so once it dials and proves itself.
    Removed(Arc<Record>),
}

impl AsRef<Record> for Known {
    fn as_ref(&self) -> &Record {
        match self {
            Known::Member(peer) => &peer.record,
            Known::Removed(record) => record,
        }
    }
}

/// A task of the link had panicked when the link was closed.
#[derive(Debug, thiserror::Error)]
#[error("a task of the link failed: {0}")]
pub struct CloseError(String);

impl IrohLink {
    /// Bind the link of the member that holds `keys` and speaks Space version `space`, and
    /// start dialing the members it knows a way to among `nodes`.
    ///
    /// The endpoint listens on every interface, at the port the member's record declares in
    /// each address family, and at a port the system assigns in a family where it declares
    /// none. Fails when the member is not among those of `nodes` now, and when the endpoint does
    /// not bind.
    ///
    /// The link goes on following `nodes`: a member that joins later is linked as `nodes` comes
    /// to hold it, a change of where a member is reached is taken up as it comes, and a member
    /// that is removed is parted with. A member whose record the link cannot read is not linked;
    /// [`IrohLink::states`] says why in place of how the link stands with it.
    pub async fn bind(
        keys: Keys,
        space: SpaceVersion,
        nodes: watch::Receiver<Arc<KnownNodes>>,
    ) -> Result<Self, BindError> {
        let node = keys.node;
        let addresses = {
            let now = nodes.borrow();
            let own = now.members.iter().find(|member| member.node == node);
            own.ok_or(BindError::NotAMember(node))?.addresses.clone()
        };
        let Keys {
            node,
            identity,
            endpoint,
            relay_file,
        } = keys;
        // A member's link presents no pass: the relays admit it as a member.
        let pinned = PinnedRelays::new(None);
        let endpoint = bound(endpoint, &addresses, &pinned).await?;
        let this = ThisNode {
            node,
            identity,
            space,
        };
        Ok(Self::start(this, endpoint, relay_file, pinned, nodes).await)
    }

    /// Build the link of `this` over `endpoint`, whose relays `pinned` pins, take up `nodes` as
    /// they are now, and follow them from then on.
    ///
    /// When this returns, the relay this node's record declares is served or why not is known,
    /// and every member is met.
    pub(crate) async fn start(
        this: ThisNode,
        endpoint: Endpoint,
        relay_file: PathBuf,
        pinned: PinnedRelays,
        mut nodes: watch::Receiver<Arc<KnownNodes>>,
    ) -> Self {
        let (requests, incoming) = mpsc::unbounded_channel();
        let (applicants, applying) = mpsc::unbounded_channel();
        let shared = Arc::new(Shared {
            bound: BoundPorts::of(&endpoint),
            endpoint,
            this,
            relay_file,
            pinned,
            access: Arc::default(),
            relays: RwLock::default(),
            serving: RwLock::default(),
            met: RwLock::default(),
            removed: CancellationToken::new(),
            closed: CancellationToken::new(),
            requests,
            applicants,
        });
        let stop = CancellationToken::new();
        let mut aligner = Aligner::new(shared.clone(), stop.clone());
        let now = nodes.borrow_and_update().clone();
        aligner.apply(&now).await;
        let mut tasks = JoinSet::new();
        tasks.spawn(accept(shared.clone(), stop.clone()));
        tasks.spawn(aligner.follow(nodes));
        Self {
            shared,
            incoming: Mutex::new(incoming),
            applicants: Mutex::new(applying),
            stop,
            tasks: Mutex::new(tasks),
        }
    }

    /// Stop dialing and accepting, close every connection and the endpoint, then stop serving
    /// this node's relay, and wait until every task of the link has ended.
    ///
    /// The relay goes last: a member that reached this node through it is told over it that the
    /// connection closes.
    ///
    /// The link keeps the ports it listened at until it is dropped, and the system has them back
    /// a moment after that: a caller that binds them again in the same process must wait for it.
    /// Fails when a task had panicked; the endpoint is closed all the same.
    pub async fn close(&self) -> Result<(), CloseError> {
        self.stop.cancel();
        self.shared.endpoint.close().await;
        self.shared.closed.cancel();
        let mut tasks = self.tasks.lock().await;
        let mut panicked = None;
        while let Some(ended) = tasks.join_next().await {
            panicked = panicked.or(ended.err());
        }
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

    async fn removed(&self) {
        self.shared.removed.cancelled().await;
    }

    fn states(&self) -> BTreeMap<NodeId, LinkState> {
        let met = self.shared.met();
        let state = |met: &Met| match met {
            Ok(Known::Member(peer)) => Some(peer.state()),
            Ok(Known::Removed(_)) => None,
            Err(invalid) => Some(unreadable(invalid).into()),
        };
        met.iter()
            .filter_map(|(node, met)| Some((*node, state(met)?)))
            .collect()
    }

    fn relays(&self) -> BTreeMap<NodeId, RelayState> {
        let home = self.shared.endpoint.home_relay_status().get();
        self.shared
            .relays()
            .iter()
            .map(|(node, relay)| (*node, relay.state(&home)))
            .collect()
    }

    fn unserved(&self, own: &Member) -> Unserved {
        let serving = self.shared.serving();
        let relay = match (&own.relay, &*serving) {
            (Some(declared), Some((served, Some(why)))) if declared == served => Some(why.clone()),
            _ => None,
        };
        Unserved {
            unbound_ports: self.shared.bound.unbound(&own.addresses),
            relay,
        }
    }

    fn relay_pass(&self, expires_at: DateTime<Utc>) -> RelayPass {
        let endpoint = self.shared.endpoint.secret_key();
        RelayPass::new(pass::sign(self.shared.this.node, endpoint, expires_at))
    }

    async fn relay_record(
        &self,
        url: RelayUrl,
        current: Option<&Relay>,
    ) -> Result<Relay, RelayCertError> {
        let (file, current) = (self.shared.relay_file.clone(), current.cloned());
        // Creating the key and signing the certificate write a file and take a few milliseconds.
        tokio::task::spawn_blocking(move || relay_record(&file, url, current.as_ref()))
            .await
            .map_err(|error| RelayCertError::Certificate(error.to_string()))?
    }
}

impl Shared {
    fn met(&self) -> RwLockReadGuard<'_, BTreeMap<NodeId, Met>> {
        self.met.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn relays(&self) -> RwLockReadGuard<'_, BTreeMap<NodeId, MemberRelay>> {
        self.relays.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn serving(&self) -> RwLockReadGuard<'_, Option<(Relay, Option<NotServed>)>> {
        self.serving.read().unwrap_or_else(PoisonError::into_inner)
    }

    /// The latest connection held with `node`, or how this link stands apart from it; none when the
    /// link has not met `node` as a member, or `node` is none any more.
    fn connection(&self, node: NodeId) -> Result<Admitted, Option<Apart>> {
        match self.met().get(&node) {
            Some(Ok(Known::Member(peer))) => peer.connection().map_err(Some),
            Some(Err(invalid)) => Err(Some(unreadable(invalid))),
            Some(Ok(Known::Removed(_))) | None => Err(None),
        }
    }

    /// The other node `node`, when the link has read its record.
    fn known(&self, node: NodeId) -> Option<Known> {
        self.met().get(&node)?.as_ref().ok().cloned()
    }

    /// The other member whose record names the endpoint key `endpoint`, when one does.
    fn peer_keyed(&self, endpoint: EndpointId) -> Option<Arc<Peer>> {
        self.met()
            .values()
            .filter_map(|met| match met {
                Ok(Known::Member(peer)) => Some(peer),
                Ok(Known::Removed(_)) | Err(_) => None,
            })
            .find(|peer| peer.record.endpoint == endpoint)
            .cloned()
    }

    /// Dial `peer` at the addresses its record declares and through the relays the link pins,
    /// and hold the exchange with it.
    async fn attempt(&self, peer: &Peer) -> Result<Admitted, DialFailure> {
        let relays = self.pinned.urls().into_iter().map(TransportAddr::Relay);
        let addresses = peer.addresses();
        let direct = addresses.iter().map(TransportAddr::Ip);
        let address = EndpointAddr::from_parts(peer.record.endpoint, direct.chain(relays));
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
    ///
    /// Once the member is removed from the Space nothing it sends is answered, and it is told so.
    /// When the member closed the connection telling this node the same, the link says so.
    async fn keep(&self, peer: &Peer, admitted: Admitted) {
        let held = async {
            tokio::join!(
                peer.hold(admitted.clone()),
                request::serve(peer.record.node, admitted.connection(), &self.requests)
            )
        };
        tokio::select! {
            biased;
            () = peer.removed.cancelled() => admitted.tell_removed(),
            _ = held => {
                if admitted.told_removed() {
                    self.removed.cancel();
                }
            }
        }
    }
}

/// How this node stands with a member whose record it cannot read, for the reason `invalid`.
fn unreadable(invalid: &InvalidRecord) -> Apart {
    Apart::InvalidRecord {
        reason: invalid.to_string(),
    }
}
