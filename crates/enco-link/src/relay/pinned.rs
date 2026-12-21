//! The relays the link uses: the endpoint reaches each at its URL, and its relay connections
//! trust only the certificates declared for them.
use crate::key_exchange::hybrid_only;
use enco_host::membership::RelayPass;
use iroh::{Endpoint, RelayConfig, RelayUrl as IrohRelayUrl};
use iroh_relay::tls::CaTlsConfig;
use rustls::{
    CertificateError, DigitallySignedStruct, Error as TlsError, RootCertStore, SignatureScheme,
    client::{
        WebPkiServerVerifier,
        danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    },
};
use rustls_pki_types::{CertificateDer, ServerName, UnixTime};
use std::{
    collections::BTreeMap,
    sync::{Arc, PoisonError, RwLock, RwLockReadGuard},
};

/// The relays a link uses, each pinned to the certificate declared for it, and the pass the link
/// presents to them.
///
/// It is the [`ServerCertVerifier`] of the endpoint's relay connections, which trusts only the
/// pinned certificates: while none is pinned, every relay is refused with
/// [`CertificateError::UnknownIssuer`].
#[derive(Debug, Clone)]
pub(crate) struct PinnedRelays {
    /// The pass presented to each relay: the ticket's on the link `IrohLink::join` gives, none on
    /// the one `IrohLink::bind` gives.
    pass: Option<RelayPass>,
    pinned: Arc<RwLock<Pinned>>,
}

/// The relays pinned now, by URL, and the verifier that trusts their certificates.
#[derive(Debug, Default)]
struct Pinned {
    relays: BTreeMap<IrohRelayUrl, CertificateDer<'static>>,
    verifier: Option<Arc<WebPkiServerVerifier>>,
}

impl PinnedRelays {
    /// The relays of a link that presents `pass` to each of them; none is pinned yet.
    pub(crate) fn new(pass: Option<RelayPass>) -> Self {
        Self {
            pass,
            pinned: Arc::default(),
        }
    }

    /// Pin `relays`, each to its certificate, in place of those pinned before; whether that
    /// changed which relays are pinned or to which certificates.
    ///
    /// The endpoint is given each relay that is new or pinned to another certificate, with the
    /// pass: a change of its relay map has it check at once how it reaches the relays. Those no
    /// longer pinned are taken from it.
    pub(crate) async fn update(
        &self,
        endpoint: &Endpoint,
        relays: BTreeMap<IrohRelayUrl, CertificateDer<'static>>,
    ) -> bool {
        let (taken, given) = {
            let mut pinned = self.pinned.write().unwrap_or_else(PoisonError::into_inner);
            if pinned.relays == relays {
                return false;
            }
            let taken: Vec<_> = pinned
                .relays
                .keys()
                .filter(|url| !relays.contains_key(*url))
                .cloned()
                .collect();
            let given: Vec<_> = relays
                .iter()
                .filter(|&(url, cert)| pinned.relays.get(url) != Some(cert))
                .map(|(url, _)| url.clone())
                .collect();
            pinned.verifier = trusting(relays.values().cloned());
            pinned.relays = relays;
            (taken, given)
        };
        for url in &taken {
            endpoint.remove_relay(url).await;
        }
        for url in given {
            let config = RelayConfig::new(url.clone(), None);
            let config = match &self.pass {
                Some(pass) => config.with_auth_token(pass.as_str()),
                None => config,
            };
            endpoint.insert_relay(url, Arc::new(config)).await;
        }
        true
    }

    /// The URLs of the relays pinned now.
    pub(crate) fn urls(&self) -> Vec<IrohRelayUrl> {
        self.pinned().relays.keys().cloned().collect()
    }

    /// Wrap this verifier as a [`CaTlsConfig`] for an iroh endpoint builder.
    pub(crate) fn ca_tls_config(&self) -> CaTlsConfig {
        let verifier = self.clone();
        CaTlsConfig::custom_server_cert_verifier(Arc::new(move |_| Ok(Arc::new(verifier.clone()))))
    }

    fn pinned(&self) -> RwLockReadGuard<'_, Pinned> {
        self.pinned.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn verifier(&self) -> Option<Arc<WebPkiServerVerifier>> {
        self.pinned().verifier.clone()
    }
}

/// A verifier that trusts `certs`; none when there is no root to trust, so that every relay is
/// refused.
fn trusting(
    certs: impl IntoIterator<Item = CertificateDer<'static>>,
) -> Option<Arc<WebPkiServerVerifier>> {
    let mut roots = RootCertStore::empty();
    roots.add_parsable_certificates(certs);
    WebPkiServerVerifier::builder_with_provider(Arc::new(roots), hybrid_only())
        .build()
        .ok()
}

impl ServerCertVerifier for PinnedRelays {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, TlsError> {
        let Some(verifier) = self.verifier() else {
            return Err(TlsError::InvalidCertificate(
                CertificateError::UnknownIssuer,
            ));
        };
        verifier.verify_server_cert(end_entity, intermediates, server_name, ocsp_response, now)
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        let Some(verifier) = self.verifier() else {
            return Err(TlsError::InvalidCertificate(
                CertificateError::UnknownIssuer,
            ));
        };
        verifier.verify_tls12_signature(message, cert, dss)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        let Some(verifier) = self.verifier() else {
            return Err(TlsError::InvalidCertificate(
                CertificateError::UnknownIssuer,
            ));
        };
        verifier.verify_tls13_signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        match self.verifier() {
            Some(verifier) => verifier.supported_verify_schemes(),
            None => hybrid_only()
                .signature_verification_algorithms
                .supported_schemes(),
        }
    }
}
