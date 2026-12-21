//! How this node stands with each relay the members' records declare.
//!
//! The endpoint reports only on the relay it holds a connection with, and of its failures names
//! only a refusal and a relay protocol it does not speak. So this node makes a TLS handshake of
//! its own with each relay from time to time, which tells the TCP, TLS and certificate layers
//! apart, and a relay's standing is read from both when it is asked for.
use super::cert::{host, iroh_relay_url, server_name};
use crate::{
    key_exchange::hybrid_client,
    route::{REDIAL_LONGEST, redial_delay},
};
use enco_core::{Relay, RelayUrl};
use enco_host::link::{RelayFailure, RelayState};
use iroh::endpoint::RelayStatus;
use rustls::{AlertDescription, Error as TlsError, RootCertStore};
use rustls_pki_types::CertificateDer;
use std::{io, sync::Arc, time::Duration};
use tokio::{net::TcpStream, sync::watch};
use tokio_rustls::TlsConnector;
use tokio_util::sync::CancellationToken;

/// How long one TCP and TLS handshake with a relay may take.
const PROBE_TIMEOUT: Duration = Duration::from_secs(5);

/// The latest handshake this node made with a relay; none while the first is under way.
pub(crate) type Probed = Option<Result<(), RelayFailure>>;

/// A relay a member's record declares, as this link takes it up.
#[derive(Clone)]
pub(crate) enum MemberRelay {
    /// The link pins the relay's certificate, reaches members through it and probes it.
    Pinned {
        declared: Relay,
        cert: CertificateDer<'static>,
        probed: watch::Receiver<Probed>,
    },
    /// The record's certificate cannot be read, so the link does not use the relay.
    Unreadable { declared: Relay, reason: String },
}

impl MemberRelay {
    /// The relay as the member's record declares it.
    pub(crate) fn declared(&self) -> &Relay {
        match self {
            Self::Pinned { declared, .. } | Self::Unreadable { declared, .. } => declared,
        }
    }

    /// The certificate the link pins for the relay; none when it cannot be read.
    pub(crate) fn pinned(&self) -> Option<&CertificateDer<'static>> {
        match self {
            Self::Pinned { cert, .. } => Some(cert),
            Self::Unreadable { .. } => None,
        }
    }

    /// How this node stands with the relay, where `home` is what the endpoint reports of the
    /// relay it holds a connection with.
    ///
    /// A failure the endpoint names comes before the layer this node's own handshake found
    /// failing, and that before a failure the endpoint gives without naming it.
    pub(crate) fn standing(&self, home: &[RelayStatus]) -> RelayState {
        let (declared, probed) = match self {
            Self::Pinned {
                declared, probed, ..
            } => (declared, probed),
            Self::Unreadable { reason, .. } => {
                return RelayState::InvalidRecord {
                    reason: reason.clone(),
                };
            }
        };
        let url = iroh_relay_url(&declared.url);
        let home = home.iter().find(|status| status.url() == &url);
        let unreached = |failure| RelayState::Unreached {
            failed: Some(failure),
        };
        if home.is_some_and(RelayStatus::is_connected) {
            return RelayState::Connected;
        }
        if let Some(reason) = home.and_then(RelayStatus::auth_denied_reason) {
            return unreached(RelayFailure::Refused {
                reason: reason.to_owned(),
            });
        }
        if home.is_some_and(RelayStatus::is_protocol_incompatible) {
            return unreached(RelayFailure::ProtocolIncompatible);
        }
        match (&*probed.borrow(), home) {
            (Some(Err(failure)), _) => unreached(failure.clone()),
            (Some(Ok(())), None) => RelayState::Reachable,
            // The endpoint is connecting to the relay it is reached through, or waits to try
            // again after a failure.
            (_, Some(home)) => RelayState::Unreached {
                failed: home.last_error().map(|error| RelayFailure::Connection {
                    reason: format!("{error:#}"),
                }),
            },
            (None, None) => RelayState::Unreached { failed: None },
        }
    }
}

/// Make a TLS handshake with the relay at `url` that trusts only `cert`, again and again until
/// `stop`, and give `probed` each outcome.
///
/// After a handshake that succeeds, the next comes after the longest wait between two attempts;
/// after one that fails, sooner, and later with each failure in a row.
pub(crate) async fn probe(
    url: RelayUrl,
    cert: CertificateDer<'static>,
    probed: watch::Sender<Probed>,
    stop: CancellationToken,
) {
    let probing = async {
        let mut failed = 0;
        loop {
            let outcome = handshake(&url, &cert).await;
            let wait = match outcome {
                Ok(()) => {
                    failed = 0;
                    REDIAL_LONGEST
                }
                Err(_) => {
                    failed += 1;
                    redial_delay(failed)
                }
            };
            probed.send_replace(Some(outcome));
            tokio::time::sleep(wait).await;
        }
    };
    stop.run_until_cancelled(probing).await;
}

/// One TCP and TLS handshake with the relay at `url`, trusting only `cert`; why it failed, by
/// the layer that failed.
async fn handshake(url: &RelayUrl, cert: &CertificateDer<'static>) -> Result<(), RelayFailure> {
    let mut roots = RootCertStore::empty();
    roots.add_parsable_certificates([cert.clone()]);
    let config = hybrid_client()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let server = server_name(url).map_err(|reason| RelayFailure::Certificate { reason })?;
    let connect = async {
        let tcp = TcpStream::connect((host(url).as_str(), url.port()))
            .await
            .map_err(|error| RelayFailure::Unreachable {
                reason: error.to_string(),
            })?;
        TlsConnector::from(Arc::new(config))
            .connect(server, tcp)
            .await
            .map(|_| ())
            .map_err(classify)
    };
    tokio::time::timeout(PROBE_TIMEOUT, connect)
        .await
        .map_err(|_| RelayFailure::Unreachable {
            reason: format!("no handshake within {}s", PROBE_TIMEOUT.as_secs()),
        })?
}

/// The layer at which a handshake that ended with `error` failed.
fn classify(error: io::Error) -> RelayFailure {
    let Some(tls) = error
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<TlsError>())
    else {
        return RelayFailure::Unreachable {
            reason: error.to_string(),
        };
    };
    let reason = tls.to_string();
    match tls {
        TlsError::InvalidCertificate(_)
        | TlsError::AlertReceived(
            AlertDescription::BadCertificate
            | AlertDescription::UnsupportedCertificate
            | AlertDescription::CertificateExpired
            | AlertDescription::CertificateUnknown
            | AlertDescription::UnknownCA,
        ) => RelayFailure::Certificate { reason },
        _ => RelayFailure::TlsHandshake { reason },
    }
}
