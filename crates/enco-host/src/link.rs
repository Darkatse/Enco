//! What the host reads of the link between this node and the other members of its Space: how it
//! stands with each of them right now.
//!
//! A "connection" in the host is a channel's; what two members keep between them is their link.
//!
//! The link itself, with its keys and its connections, is the adapter the application binds;
//! it keeps these facts in memory, and nothing stores them.
use enco_space::SpaceVersion;
use serde::Serialize;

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
