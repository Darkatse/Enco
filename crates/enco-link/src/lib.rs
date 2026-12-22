//! The link between this node and the other members of its Space: one authenticated connection
//! with each of them, over iroh.
//!
//! A connection is held only once its key exchange was the hybrid post-quantum group, both ends
//! speak one Space version, and each has proven to the other which member it is. The link reads
//! its keys, the member records and the Space version it is given, and nothing else. It carries
//! the host's requests between members as bytes; what they say belongs to the host.
//!
//! Members reach one another at the addresses their records declare, and through the relays
//! their records declare: a member that declares one serves it from its own process, and the
//! others trust only the certificate its record names.
//!
//! The link also hears nodes that ask to join the Space with a ticket: they prove their record's
//! keys on the connection, present the secret once the member proved itself, and are handed to
//! the host as applicants.
#![warn(missing_docs)]
mod admission;
mod binding;
mod endpoint;
mod exchange;
mod frame;
mod identity;
mod joining;
mod key_exchange;
mod keys;
mod link;
mod peer;
mod proof;
mod record;
mod relay;
mod request;
mod route;

pub use binding::BindError;
pub use joining::JoinFailure;
pub use key_exchange::install_crypto_provider;
pub use keys::{KeyFiles, Keys, PublicKeys};
pub use link::{CloseError, IrohLink};
