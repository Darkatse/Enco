//! The link between this node and the other members of its Space, as the host sees it.
//!
//! It is the port the link's adapter implements, and how the link stands with each member right
//! now. A "connection" in the host is a channel's; what two members keep between them is their
//! link. The link also hears nodes that are not members yet and ask to join.
//!
//! The link itself, with its keys and its connections, is the adapter the application binds. It
//! reads the members' records and nothing else of the control plane, and what it knows of each
//! member it keeps in memory.
use crate::tickets::Applicant;
use async_trait::async_trait;
use enco_core::NodeId;
use enco_space::SpaceVersion;
use serde::Serialize;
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
    /// Fails when no connection is held with the member, when the connection is lost or the
    /// member's host lets go of the request before an answer has arrived, and when the request
    /// or the answer is longer than [`MESSAGE_MAX_BYTES`]. A request that failed may have
    /// reached the member all the same. Dropping the future gives the request up.
    async fn request(&self, member: NodeId, request: Vec<u8>) -> Result<Vec<u8>, Unreached>;

    /// The next request a member sent to this node; none once the link takes no more.
    ///
    /// The requests wait here in the order they arrived, for the one reader that answers them.
    async fn incoming(&self) -> Option<Incoming>;

    /// The next node that asks to join with a ticket; none once the link takes no more.
    ///
    /// The applicants wait here in the order they arrived, for the one reader that has them
    /// join.
    async fn applicant(&self) -> Option<Applicant>;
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

/// A request found no answer: the member was not connected, or did not answer.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{reason}")]
pub struct Unreached {
    /// The account of what failed, as the layer that failed gives it.
    pub reason: String,
}

/// The link of a node that reaches no other member and that none reaches.
///
/// A node founds its Space with it: until a second member joins there is no one to link to.
#[derive(Debug, Clone, Copy, Default)]
pub struct Unlinked;

#[async_trait]
impl Link for Unlinked {
    async fn request(&self, member: NodeId, _: Vec<u8>) -> Result<Vec<u8>, Unreached> {
        Err(Unreached {
            reason: format!("this node has no link to {member}"),
        })
    }

    async fn incoming(&self) -> Option<Incoming> {
        None
    }

    async fn applicant(&self) -> Option<Applicant> {
        None
    }
}

/// How this node's link stands with another member right now.
///
/// A pair of members is linked by one authenticated transport connection, which the end that
/// can reach the other dials.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LinkStanding {
    /// The two are connected, and each end has proven to the other which member it is.
    Connected,
    /// Not connected; this node dials the member, and goes on dialing.
    Dialing {
        /// Why the latest attempt failed; none until one has failed since the link started or
        /// the nodes were last connected.
        failed: Option<DialFailure>,
    },
    /// Not connected; the member dials this node, which declares an address.
    Awaited,
    /// Neither end declares an address, so neither can dial the other.
    NoRoute,
    /// Not connected, and neither dialed nor awaited: this node's link cannot read the member's
    /// record.
    InvalidRecord {
        /// What in the record it cannot read, as the link gives it.
        reason: String,
    },
}

/// Why an attempt to connect to a member failed.
///
/// What answers at a member's addresses holds the key the member's end is addressed by; that
/// it is the member is what the attempt was to prove. Only what it said gives one of the last
/// three reasons: an attempt that it left, or that took too long, is one without a connection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DialFailure {
    /// No connection came about, and not for one of the reasons the other variants give.
    ///
    /// Usually nothing answered at the member's addresses, or the connection was lost or took
    /// too long before either end had turned the other away.
    NoConnection {
        /// The account of what failed, as the layer that failed gives it.
        reason: String,
    },
    /// What answered speaks another Space version, and nodes of different versions do not
    /// connect.
    SpaceVersion {
        /// The version this node speaks.
        ours: SpaceVersion,
        /// The version it speaks.
        theirs: SpaceVersion,
    },
    /// What answered did not prove that it is the member: it gave no proof, or one that the
    /// member's record does not bear out.
    Unproven,
    /// What answered said that it does not take this node for a member.
    Refused,
}
