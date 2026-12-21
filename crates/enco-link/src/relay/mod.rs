//! The Space's relays as this link takes them up.
//!
//! The link pins each to its certificate and gives it to the endpoint, signs the passes that
//! let a ticket's holder through them, serves the relay this node declares, and says how this
//! node stands with each.
mod cert;
pub(crate) mod pass;
mod pinned;
mod probe;
mod server;

pub(crate) use cert::{iroh_relay_url, parse_certificate, relay_record};
pub(crate) use pinned::PinnedRelays;
pub(crate) use probe::{MemberRelay, probe};
pub(crate) use server::{MemberAccess, RelayServer};
