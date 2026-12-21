//! The cryptography of the link: the one key-exchange group its endpoint and relays agree on, and
//! the process's default TLS implementation.
use rustls::{
    ClientConfig, ConfigBuilder, ServerConfig, WantsVerifier,
    crypto::{CryptoProvider, aws_lc_rs},
};
use std::sync::Arc;

/// Install aws-lc-rs as the process's default TLS implementation, unless one is installed.
///
/// The relay's server brings ring into the build beside aws-lc-rs, and with two to choose from
/// rustls picks no default by itself: whatever builds a TLS configuration without naming one,
/// such as a channel's `wss://` connection, would fail. So the application calls this once, as
/// it starts, before anything builds one.
pub fn install_crypto_provider() {
    if CryptoProvider::get_default().is_none() {
        // Only another thread's install can come between the check and this one, and either
        // leaves aws-lc-rs installed.
        let _ = aws_lc_rs::default_provider().install_default();
    }
}

/// aws-lc-rs's provider with X25519MLKEM768, the hybrid post-quantum group, as its only
/// key-exchange group.
///
/// An endpoint or relay built on it offers and accepts no other group, so every handshake it
/// completes agreed on this one. That is the whole guarantee: iroh does not say afterwards which
/// group a connection agreed on.
pub(crate) fn hybrid_only() -> Arc<CryptoProvider> {
    Arc::new(CryptoProvider {
        kx_groups: vec![aws_lc_rs::kx_group::X25519MLKEM768],
        ..aws_lc_rs::default_provider()
    })
}

/// A client configuration on [`hybrid_only`], at the protocol versions rustls holds safe.
#[expect(
    clippy::expect_used,
    reason = "the hybrid provider keeps aws-lc-rs's TLS 1.3 suites, which the safe versions take"
)]
pub(crate) fn hybrid_client() -> ConfigBuilder<ClientConfig, WantsVerifier> {
    ClientConfig::builder_with_provider(hybrid_only())
        .with_safe_default_protocol_versions()
        .expect("the hybrid provider speaks TLS 1.3")
}

/// A server configuration on [`hybrid_only`], at the protocol versions rustls holds safe.
#[expect(
    clippy::expect_used,
    reason = "the hybrid provider keeps aws-lc-rs's TLS 1.3 suites, which the safe versions take"
)]
pub(crate) fn hybrid_server() -> ConfigBuilder<ServerConfig, WantsVerifier> {
    ServerConfig::builder_with_provider(hybrid_only())
        .with_safe_default_protocol_versions()
        .expect("the hybrid provider speaks TLS 1.3")
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustls::RootCertStore;

    /// This crate's tests link the relay's server, and with it ring beside aws-lc-rs.
    #[test]
    #[expect(
        deprecated,
        reason = "a channel's `wss://` connection builds its configuration so, from the default"
    )]
    fn with_ring_linked_too_the_installed_default_builds_tls_configurations() {
        install_crypto_provider();
        install_crypto_provider();
        // Building without naming an implementation panics while rustls has no default.
        let _ = ClientConfig::builder()
            .with_root_certificates(RootCertStore::empty())
            .with_no_client_auth();
    }
}
