//! The relay's key and its self-signed P-384 certificate, the record a member declares of its
//! relay, and the text both are kept as.
use crate::key_exchange::hybrid_only;
use data_encoding::BASE64;
use enco_core::{Relay, RelayCertificate, RelayUrl};
use enco_host::{
    key_file::{self, KeyError},
    link::RelayCertError,
};
use rcgen::{CertificateParams, KeyPair, PKCS_ECDSA_P384_SHA384};
use rustls::{RootCertStore, sign::CertifiedKey};
use rustls_pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName};
use std::path::Path;
use url::Host;

/// Prefix of a relay private key stored on disk.
const KEY_TAG: &str = "ecdsa-p384:";

/// Prefix of a self-signed relay certificate stored in a member record.
const CERT_TAG: &str = "x509-der:";

/// The private key a node's relay signs its TLS sessions with: ECDSA P-384 in PKCS#8 DER.
pub(crate) struct RelayKey(KeyPair);

impl RelayKey {
    /// Generate a new ECDSA P-384 key pair, in the text form its key file keeps.
    pub(crate) fn generate() -> Result<String, String> {
        let pair = KeyPair::generate_for(&PKCS_ECDSA_P384_SHA384).map_err(|e| e.to_string())?;
        Ok(format!("{KEY_TAG}{}", BASE64.encode(&pair.serialize_der())))
    }

    /// Parse the text kept in `relay.key`.
    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        let encoded = text
            .strip_prefix(KEY_TAG)
            .ok_or_else(|| format!("the relay key does not begin with {KEY_TAG}"))?;
        let der = BASE64
            .decode(encoded.as_bytes())
            .map_err(|error| error.to_string())?;
        let pair = KeyPair::from_pkcs8_der_and_sign_algo(
            &PrivatePkcs8KeyDer::from(der),
            &PKCS_ECDSA_P384_SHA384,
        )
        .map_err(|error| error.to_string())?;
        Ok(Self(pair))
    }

    /// Open an existing relay private key from `path`.
    pub(crate) fn open(path: &Path) -> Result<Self, KeyError> {
        key_file::open(path, Self::parse)
    }

    /// The private key as rustls expects it for building a `ServerConfig`.
    pub(crate) fn private_key_der(&self) -> PrivateKeyDer<'static> {
        PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(self.0.serialize_der()))
    }

    /// Mint a self-signed X.509 certificate for `url`'s host signed by this key.
    pub(crate) fn sign_certificate(&self, url: &RelayUrl) -> Result<RelayCertificate, String> {
        let params = CertificateParams::new(vec![host(url)]).map_err(|e| e.to_string())?;
        let cert = params.self_signed(&self.0).map_err(|e| e.to_string())?;
        Ok(RelayCertificate::new(format!(
            "{CERT_TAG}{}",
            BASE64.encode(cert.der().as_ref())
        )))
    }

    /// Whether `cert` is a valid certificate whose public key matches this private key.
    pub(crate) fn matches(&self, cert: &RelayCertificate) -> bool {
        let Ok(cert_der) = parse_certificate(cert) else {
            return false;
        };
        CertifiedKey::from_der(vec![cert_der], self.private_key_der(), &hybrid_only()).is_ok()
    }
}

/// The record of a relay this node would run at `url`, with the key kept at `key_file`, which
/// is created when it is not there.
///
/// It is `current` when that is at `url` and its certificate is of the key, so declaring the
/// same relay again changes nothing; otherwise the key signs a new certificate for `url`. The key
/// is never replaced, so a record it signed stays served by it.
pub(crate) fn relay_record(
    key_file: &Path,
    url: RelayUrl,
    current: Option<&Relay>,
) -> Result<Relay, RelayCertError> {
    let key = key_file::ensure(key_file, RelayKey::generate, RelayKey::parse)?;
    if let Some(current) = current
        && current.url == url
        && key.matches(&current.certificate)
    {
        return Ok(current.clone());
    }
    let certificate = key
        .sign_certificate(&url)
        .map_err(RelayCertError::Certificate)?;
    Ok(Relay { url, certificate })
}

/// Decode `cert` into a DER certificate validated as a rustls trust anchor.
pub(crate) fn parse_certificate(
    cert: &RelayCertificate,
) -> Result<CertificateDer<'static>, String> {
    let encoded = cert
        .as_str()
        .strip_prefix(CERT_TAG)
        .ok_or_else(|| format!("the relay certificate does not begin with {CERT_TAG}"))?;
    let bytes = BASE64
        .decode(encoded.as_bytes())
        .map_err(|error| error.to_string())?;
    let der = CertificateDer::from(bytes);
    let mut store = RootCertStore::empty();
    store
        .add(der.clone())
        .map_err(|error| format!("unusable X.509 certificate: {error}"))?;
    Ok(der)
}

/// `url`'s host as the relay's certificate names it, and as a TCP connection dials it: an IPv6
/// address without brackets.
pub(crate) fn host(url: &RelayUrl) -> String {
    match url.host() {
        Host::Domain(domain) => domain.to_owned(),
        Host::Ipv4(addr) => addr.to_string(),
        Host::Ipv6(addr) => addr.to_string(),
    }
}

/// `url`'s host as a TLS handshake names the server it expects.
pub(crate) fn server_name(url: &RelayUrl) -> Result<ServerName<'static>, String> {
    match url.host() {
        Host::Domain(domain) => {
            ServerName::try_from(domain.to_owned()).map_err(|error| error.to_string())
        }
        Host::Ipv4(addr) => Ok(ServerName::IpAddress(addr.into())),
        Host::Ipv6(addr) => Ok(ServerName::IpAddress(addr.into())),
    }
}

/// `url` as iroh names a relay.
pub(crate) fn iroh_relay_url(url: &RelayUrl) -> iroh::RelayUrl {
    iroh::RelayUrl::from(url.url().clone())
}
