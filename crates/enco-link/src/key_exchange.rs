//! The cryptography the link's endpoint is given: its one key-exchange group.
use rustls::crypto::{CryptoProvider, aws_lc_rs};
use std::sync::Arc;

/// aws-lc-rs's provider with X25519MLKEM768, the hybrid post-quantum group, as its only
/// key-exchange group.
///
/// An endpoint built on it offers and accepts no other group, so every handshake it completes
/// agreed on this one. That is the whole guarantee: iroh does not say afterwards which group a
/// connection agreed on.
pub(crate) fn hybrid_only() -> Arc<CryptoProvider> {
    Arc::new(CryptoProvider {
        kx_groups: vec![aws_lc_rs::kx_group::X25519MLKEM768],
        ..aws_lc_rs::default_provider()
    })
}
