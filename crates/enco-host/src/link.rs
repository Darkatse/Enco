//! The link between this node and the other members of its Space, as the host sees it.
//!
//! It is the port the link's adapter implements, and how the link stands with each member and
//! each member's relay right now. A "connection" in the host is a channel's; what two members
//! keep between them is their link. The link also hears nodes that are not members yet and ask
//! to join.
//!
//! The link itself, with its keys and its connections, is the adapter the application binds. It
//! reads the members' records and nothing else of the control plane, and what it knows of each
//! member it keeps in memory.
use crate::{
    key_file::KeyError,
    membership::{Applicant, RelayPass},
};
use async_trait::async_trait;
use enco_core::{DateTime, Member, NodeId, Relay, RelayUrl, Utc};
use enco_space::SpaceVersion;
use serde::Serialize;
use std::collections::BTreeMap;
use tokio::sync::oneshot;

/// The most bytes a request or an answer may have.
///
/// A link refuses to send a longer one, and the end that reads a longer one stops reading; the
/// request then finds no answer.
pub const MESSAGE_MAX_BYTES: usize = 16 * 1024 * 1024;

/// What carries requests between this node and the other members of its Space.
///
/// A request goes to one member, whose host answers it. Both ends have proven to each other
/// which member they are before any request passes, so a request that arrives comes from a
/// member. What a request and its answer say is the host's own matter: the link carries bytes.
///
/// The link also hears nodes that are not members yet and ask to join with a ticket; each has
/// proven, on the connection it dialed, that it holds the keys its record names.
#[async_trait]
pub trait Link: Send + Sync {
    /// Send `request` to `member` and wait for the answer of its host.
    ///
    /// Fails with [`Unreached::Apart`] when no connection is held with the member, so nothing
    /// was sent; the variant carries how the link stood apart from the member when it checked,
    /// or none when the link has not met the member yet. Fails with [`Unreached::Unanswered`]
    /// when the request may have reached the member: the connection was lost, the member's host
    /// let go of the request, or the request or the answer is longer than [`MESSAGE_MAX_BYTES`].
    /// Dropping the future gives the request up, which the member's host hears of
    /// ([`Incoming::given_up`]).
    async fn request(&self, member: NodeId, request: Vec<u8>) -> Result<Vec<u8>, Unreached>;

    /// The next request a member sent to this node; none once the link takes no more.
    ///
    /// The requests wait here in the order they arrived, for the one reader that answers them.
    /// Dropping the future before it resolves takes no request: the next call gives it.
    async fn incoming(&self) -> Option<Incoming>;

    /// The next node that asks to join with a ticket; none once the link takes no more.
    ///
    /// The applicants wait here in the order they arrived, for the one reader that has them
    /// join.
    async fn applicant(&self) -> Option<Applicant>;

    /// Wait until a member says that this node was removed from the Space.
    ///
    /// The member says so on a connection on which each end has proven to the other which node it
    /// is, whichever end dialed it. It resolves again whenever it is called after that.
    async fn removed(&self);

    /// How this node's link stands with each other member it knows right now.
    ///
    /// A member the link has not met is absent.
    fn states(&self) -> BTreeMap<NodeId, LinkState>;

    /// How this node stands right now with the relay each member's record declares, this node's
    /// own included, by the member that runs it.
    ///
    /// A relay the link has not taken up from the records yet is absent.
    fn relays(&self) -> BTreeMap<NodeId, RelayState>;

    /// What `own`, this node's member record, declares that this node does not serve now.
    fn unserved(&self, own: &Member) -> Unserved;

    /// A pass, signed by this node, that has the Space's relays let through a node that holds
    /// one of its tickets, until `expires_at`.
    fn relay_pass(&self, expires_at: DateTime<Utc>) -> RelayPass;

    /// The record of a relay this node would run at `url`.
    ///
    /// It is `current` when that is at `url` and its certificate is of this node's relay key,
    /// otherwise a new certificate of that key. The key is created the first time and is one for
    /// every record, also for those asked for at once. Fails when the key file cannot be created or
    /// read, or the certificate cannot be signed.
    async fn relay_record(
        &self,
        url: RelayUrl,
        current: Option<&Relay>,
    ) -> Result<Relay, RelayCertError>;
}

/// A request a member sent to this node, to be answered once.
#[derive(Debug)]
pub struct Incoming {
    from: NodeId,
    request: Vec<u8>,
    answer: oneshot::Sender<Vec<u8>>,
}

impl Incoming {
    /// The request `request` as it arrived from the member `from`, and where its answer appears.
    ///
    /// `from` is the member that the connection's other end has proven to be. The answer's end
    /// fails when the request is dropped unanswered.
    pub fn new(from: NodeId, request: Vec<u8>) -> (Self, oneshot::Receiver<Vec<u8>>) {
        let (answer, answered) = oneshot::channel();
        let incoming = Self {
            from,
            request,
            answer,
        };
        (incoming, answered)
    }

    /// The member that sent it.
    pub fn from(&self) -> NodeId {
        self.from
    }

    /// What the member sent.
    pub fn request(&self) -> &[u8] {
        &self.request
    }

    /// Wait until the member no longer waits for the answer: it gave the request up, or the
    /// connection it came on was lost.
    pub async fn given_up(&mut self) {
        self.answer.closed().await;
    }

    /// Answer the member with `answer`.
    pub fn answer(self, answer: Vec<u8>) {
        // The member has stopped waiting when its end is gone; there is no one to tell.
        let _ = self.answer.send(answer);
    }
}

/// Why a request to a member failed, by what is known to have happened.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Unreached {
    /// No connection was held with the member, so nothing was sent.
    ///
    /// Carries how the link stood apart from the member at that check, or none when the link
    /// has not met the member yet.
    #[error("no connection is held with the member")]
    Apart(Option<Apart>),
    /// The request may have reached the member, and no answer came.
    ///
    /// The connection was lost, the member's host let go of the request, or the request or the
    /// answer was longer than a message may be.
    #[error("no answer came: {reason}")]
    Unanswered {
        /// The account of what failed, as the layer that failed gives it.
        reason: String,
    },
}

/// The link of a node that reaches no other member and that none reaches.
///
/// A node founds its Space with it: until a second member joins there is no one to link to. It
/// holds no keys and no endpoint, so it reports no relay and nothing unserved, its relay pass
/// lets no one through, and it makes no relay record.
#[derive(Debug, Clone, Copy, Default)]
pub struct Unlinked;

#[async_trait]
impl Link for Unlinked {
    async fn request(&self, _: NodeId, _: Vec<u8>) -> Result<Vec<u8>, Unreached> {
        Err(Unreached::Apart(None))
    }

    async fn incoming(&self) -> Option<Incoming> {
        None
    }

    async fn applicant(&self) -> Option<Applicant> {
        None
    }

    async fn removed(&self) {
        std::future::pending().await
    }

    fn states(&self) -> BTreeMap<NodeId, LinkState> {
        BTreeMap::new()
    }

    fn relays(&self) -> BTreeMap<NodeId, RelayState> {
        BTreeMap::new()
    }

    fn unserved(&self, _: &Member) -> Unserved {
        Unserved::default()
    }

    fn relay_pass(&self, _: DateTime<Utc>) -> RelayPass {
        RelayPass::new(String::new())
    }

    async fn relay_record(&self, _: RelayUrl, _: Option<&Relay>) -> Result<Relay, RelayCertError> {
        Err(RelayCertError::Certificate(
            "a node without a link holds no relay key".into(),
        ))
    }
}

/// How this node's link stands with another member right now.
///
/// A pair of members is linked by an authenticated transport connection, which either end dials
/// that knows a way to the other: an address the other declares, or a relay. When both dialed at
/// once there are two, and the link lasts as long as either. In JSON every state is one object
/// tagged by `kind`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LinkState {
    /// The two are connected, and each end has proven to the other which member it is.
    Connected,
    /// Not connected, and how the two stand apart; in JSON this is tagged by its own `kind`.
    #[serde(untagged)]
    Apart(Apart),
}

/// Whether `links`, how a node stands with the other members, hold a connection with `node`.
pub(crate) fn is_connected(links: &BTreeMap<NodeId, LinkState>, node: NodeId) -> bool {
    links.get(&node) == Some(&LinkState::Connected)
}

impl From<Apart> for LinkState {
    fn from(apart: Apart) -> Self {
        Self::Apart(apart)
    }
}

/// How this node's link stands with a member it knows while no connection is held with it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Apart {
    /// This node knows a way to the member, and goes on dialing it.
    Dialing {
        /// Why the latest attempt failed; none until one has failed since the link started or
        /// the nodes were last connected.
        failed: Option<DialFailure>,
    },
    /// This node knows no way to the member, and declares an address at which the member dials
    /// it.
    Awaited {
        /// Why the latest attempt failed, as this end saw it; none until one has failed since
        /// the link started or the nodes were last connected.
        failed: Option<DialFailure>,
    },
    /// Neither end declares an address and the Space runs no relay this node can use, so neither
    /// can dial the other.
    NoRoute,
    /// Neither dialed nor awaited: this node's link cannot read the member's record.
    InvalidRecord {
        /// What in the record it cannot read, as the link gives it.
        reason: String,
    },
}

/// Why the latest attempt to connect with a member failed, as this end of it saw.
///
/// Either end records it. The other end of the attempt holds the key the member's end is
/// addressed by: the end that dialed reached the endpoint the member's record names, and the
/// handshake gave the end that accepted the dialer's endpoint key. That it is the member is
/// what the attempt was to prove. Only what the other end said gives one of the last three
/// reasons: an attempt that it left, or that took too long, is one without a connection. A
/// dialer says nothing as it turns away, so that is all the end that accepted learns when the
/// dialer does not admit it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DialFailure {
    /// No connection came about, and not for one of the reasons the other variants give.
    ///
    /// Usually nothing answered where the end that dialed tried, or the connection was lost or
    /// took too long before either end had turned the other away.
    NoConnection {
        /// The account of what failed, as the layer that failed gives it.
        reason: String,
    },
    /// The other end of the attempt speaks another Space version, and nodes of different
    /// versions do not connect.
    SpaceVersion {
        /// The version this node speaks.
        ours: SpaceVersion,
        /// The version it speaks.
        theirs: SpaceVersion,
    },
    /// The other end of the attempt did not prove that it is the member: it gave no proof, or
    /// one that the member's record does not bear out.
    Unproven,
    /// The other end said that it does not take this node for a member; only the end that
    /// dialed reads this.
    Refused,
}

/// How this node stands with the relay a member's record declares.
///
/// The endpoint holds a connection with one relay, through which the other members reach this
/// node; it uses another only to reach a member that is reached through that one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RelayState {
    /// This node is connected to the relay, and the other members reach it through this one.
    Connected,
    /// A handshake with the relay succeeds; the other members reach this node through another.
    Reachable,
    /// The relay was not reached.
    Unreached {
        /// Why the latest try failed; none while this node is connecting to it, or before the
        /// first try ends.
        failed: Option<RelayFailure>,
    },
    /// The certificate the member's record declares cannot be read, so this node does not use
    /// the relay.
    InvalidRecord {
        /// What in the certificate cannot be read.
        reason: String,
    },
}

/// Why this node did not reach a member's relay, by the layer that failed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RelayFailure {
    /// No TCP connection came about, or the handshake did not finish in time.
    Unreachable {
        /// What failed, as the transport gives it.
        reason: String,
    },
    /// The TLS handshake failed, for example because the relay does not take the hybrid key
    /// exchange.
    TlsHandshake {
        /// What the TLS layer reported.
        reason: String,
    },
    /// The relay presented another certificate than the one the member's record declares.
    Certificate {
        /// What certificate verification reported.
        reason: String,
    },
    /// The relay speaks no relay protocol version this node accepts.
    ProtocolIncompatible,
    /// The relay refused this node's endpoint.
    Refused {
        /// The reason the relay gave.
        reason: String,
    },
    /// The connection this node keeps with the relay it is reached through failed or was lost,
    /// while a TLS handshake with it succeeds or has not been tried yet.
    Connection {
        /// What failed, as the endpoint gives it.
        reason: String,
    },
}

/// What this node's member record declares that this node does not serve now.
///
/// The record is the control plane's, so it can change at any time; the link serves what the
/// record declared when the link started, and the relay it declares from when the link takes
/// up each change.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Unserved {
    /// The UDP ports the record declares that the endpoint did not bind when the link started.
    ///
    /// They are in ascending order. Enco binds them once it restarts; until then the other
    /// members cannot dial this node there.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unbound_ports: Vec<u16>,
    /// Why this node does not serve the relay the record declares; none when it does, when the
    /// record declares none, or when the link has not taken up the record yet.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relay: Option<NotServed>,
}

impl Unserved {
    /// Whether this node serves everything its record declares.
    pub fn is_empty(&self) -> bool {
        self.unbound_ports.is_empty() && self.relay.is_none()
    }
}

/// Why this node does not serve the relay its record declares.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, thiserror::Error)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NotServed {
    /// The relay's key file cannot be read, or the certificate in the record is not of its key;
    /// declaring the relay again issues a certificate of the key.
    #[error("it has no usable key for the certificate in this node's record: {reason}")]
    Key {
        /// What failed.
        reason: String,
    },
    /// The relay cannot listen at the port its URL names, for example because another program
    /// holds it; Enco tries again when it restarts.
    #[error("it cannot listen at its port: {reason}")]
    Listen {
        /// What failed.
        reason: String,
    },
}

/// Why the record of a relay this node would run could not be made.
#[derive(Debug, thiserror::Error)]
pub enum RelayCertError {
    /// The relay's key file cannot be created or read.
    #[error(transparent)]
    Key(#[from] KeyError),
    /// The relay's certificate cannot be signed.
    #[error("cannot sign the relay's certificate: {0}")]
    Certificate(String),
}
