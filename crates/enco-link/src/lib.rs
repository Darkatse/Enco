//! The link between this node and the other members of its Space: one authenticated connection
//! with each of them, over iroh.
//!
//! A connection is held only once its key exchange was the hybrid post-quantum group, both ends
//! speak one Space version, and each has proven to the other which member it is. The link reads
//! its keys, the member records and the Space version it is given, and nothing else; what a
//! connection carries belongs to the host.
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
mod route;

pub use keys::{KeyFiles, Keys, PublicKeys};
pub use link::{BindError, CloseError, IrohLink};
pub use record::InvalidRecord;
