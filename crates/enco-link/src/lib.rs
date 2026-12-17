//! The link between this node and the other members of its Space: one authenticated connection
//! with each of them, over iroh.
//!
//! A connection is held only once its key exchange was the hybrid post-quantum group, both ends
//! speak one Space version, and each has proven to the other which member it is. The link reads
//! its keys, the member records and the Space version it is given, and nothing else. It carries
//! the host's requests between members as bytes; what they say belongs to the host.
#![warn(missing_docs)]
mod admission;
mod endpoint;
mod identity;
mod key_exchange;
mod keys;
mod link;
mod peer;
mod proof;
mod record;
mod request;
mod route;

pub use keys::{KeyFiles, Keys, PublicKeys};
pub use link::{BindError, CloseError, IrohLink};
