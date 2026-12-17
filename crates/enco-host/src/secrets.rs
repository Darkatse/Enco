//! This node's secrets store: the one owner that seals, opens and publishes secrets.
//!
//! The store keeps sealed values alone; a value is plaintext only in the set the vault publishes
//! and where a reader hands it on.
mod keys;
mod sealing;
mod vault;

pub use keys::ensure_key_pair;
pub use sealing::SealError;
pub use vault::{Vault, VaultError};

pub use crate::store::JoinRefused;
