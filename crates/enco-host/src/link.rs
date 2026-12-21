//! The link between this node and the other members of its Space, as the host sees it.
//!
//! It is the port the link's adapter implements, and how the link stands with each member right
//! now. A "connection" in the host is a channel's; what two members keep between them is their
//! link. The link also hears nodes that are not members yet and ask to join.
//!
//! The link itself, with its keys and its connections, is the adapter the application binds. It
//! reads the members' records and nothing else of the control plane, and what it knows of each
//! member it keeps in memory.
use crate::membership::Applicant;
use async_trait::async_trait;
use enco_core::NodeId;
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
    /// Dropping the future gives the request up.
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

    /// How this node's link stands with each other member it knows right now.
    ///
    /// A member the link has not met is absent.
    fn states(&self) -> BTreeMap<NodeId, LinkState>;
}

/// A request a member sent to this node, to be answered once.
#[derive(Debug)]
pub struct Incoming {
    request: Vec<u8>,
    answer: oneshot::Sender<Vec<u8>>,
}

impl Incoming {
    /// The request `request` as it arrived, and where its answer appears.
    ///
    /// The answer's end fails when the request is dropped unanswered.
    pub fn new(request: Vec<u8>) -> (Self, oneshot::Receiver<Vec<u8>>) {
        let (answer, answered) = oneshot::channel();
        (Self { request, answer }, answered)
    }

    /// What the member sent.
    pub fn request(&self) -> &[u8] {
        &self.request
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
/// A node founds its Space with it: until a second member joins there is no one to link to.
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

    fn states(&self) -> BTreeMap<NodeId, LinkState> {
        BTreeMap::new()
    }
}

/// How this node's link stands with another member right now.
///
/// A pair of members is linked by one authenticated transport connection, which the end that
/// can reach the other dials. In JSON every state is one object tagged by `kind`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LinkState {
    /// The two are connected, and each end has proven to the other which member it is.
    Connected,
    /// Not connected, and how the two stand apart; in JSON this is tagged by its own `kind`.
    #[serde(untagged)]
    Apart(Apart),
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
    /// This node dials the member, and goes on dialing.
    Dialing {
        /// Why the latest attempt failed; none until one has failed since the link started or
        /// the nodes were last connected.
        failed: Option<DialFailure>,
    },
    /// The member dials this node, which declares an address.
    Awaited {
        /// Why the latest attempt failed, as this end saw it; none until one has failed since
        /// the link started or the nodes were last connected.
        failed: Option<DialFailure>,
    },
    /// Neither end declares an address, so neither can dial the other.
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
    /// Usually nothing answered at the addresses the end that dialed tried, or the connection
    /// was lost or took too long before either end had turned the other away.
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
