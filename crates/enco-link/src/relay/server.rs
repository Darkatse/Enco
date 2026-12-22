//! The relay this node serves when its record declares one.
//!
//! It is an iroh relay over HTTPS on the port its URL names, that takes only the hybrid key
//! exchange and lets through the nodes the Space has records of and the holders of a member's pass.
use super::{
    cert::{RelayKey, iroh_relay_url, parse_certificate},
    pass,
};
use crate::{endpoint::parse_id, key_exchange::hybrid_server};
use bytes::Bytes;
use chrono::Utc;
use enco_core::{Member, NodeId, Relay, RelayUrl};
use enco_host::{KnownNodes, link::NotServed};
use http::{Method, StatusCode, header::ACCESS_CONTROL_ALLOW_ORIGIN};
use http_body_util::Full;
use iroh::PublicKey;
use iroh_relay::{
    http::ProtocolVersion,
    server::{
        Access, AccessControl, ClientRequest, Handlers, RelayService, RelayUrls,
        http_server::{BytesBody, HyperError, TlsConfig},
    },
};
use std::{
    collections::BTreeMap,
    io::ErrorKind,
    net::{Ipv4Addr, Ipv6Addr, SocketAddr},
    path::Path,
    sync::{Arc, PoisonError, RwLock},
    time::Duration,
};
use tokio::{net::TcpListener, task::JoinHandle};
use tokio_util::sync::CancellationToken;
use url::Host;

/// How long an incoming connection to the relay may take to finish TLS and its upgrade.
const ESTABLISH_TIMEOUT: Duration = Duration::from_secs(30);

/// Whom this node's relay lets through: the nodes the Space has records of, and a node that
/// presents a pass a member signed, until the pass expires.
///
/// It knows a node by the endpoint key its record names. The relay only carries what two ends
/// say to each other; who they are, they prove to each other. So a removed node is told by the
/// members, and is not kept out here: one that reaches them through the relay alone would never
/// learn that it is to stop.
#[derive(Debug, Default)]
pub(crate) struct RelayAccess(RwLock<Endpoints>);

/// The endpoint keys the nodes' records name, by node.
#[derive(Debug, Default)]
struct Endpoints {
    members: BTreeMap<NodeId, PublicKey>,
    removed: BTreeMap<NodeId, PublicKey>,
}

impl RelayAccess {
    /// Let `nodes` through from now on, in place of those before; a node whose endpoint cannot
    /// be read cannot connect, so it is left out.
    pub(crate) fn admit(&self, nodes: &KnownNodes) {
        let endpoints = |nodes: &[Member]| {
            let endpoint = |node: &Member| Some((node.node, parse_id(&node.endpoint).ok()?));
            nodes.iter().filter_map(endpoint).collect()
        };
        *self.0.write().unwrap_or_else(PoisonError::into_inner) = Endpoints {
            members: endpoints(&nodes.members),
            removed: endpoints(&nodes.removed),
        };
    }
}

impl AccessControl for RelayAccess {
    async fn on_connect(&self, request: &ClientRequest) -> Access {
        let Endpoints { members, removed } =
            &*self.0.read().unwrap_or_else(PoisonError::into_inner);
        let endpoint = request.endpoint_id();
        let mut known = members.values().chain(removed.values());
        let admitted = known.any(|node| *node == endpoint)
            || request
                .auth_token()
                .is_some_and(|token| pass::verify(&token, members, Utc::now()));
        if admitted {
            Access::Allow
        } else {
            Access::Deny {
                reason: Some("the Space knows no node at this endpoint".into()),
            }
        }
    }
}

/// The relay this node serves, until it is shut down.
pub(crate) struct RelayServer {
    stop: CancellationToken,
    task: JoinHandle<()>,
}

impl RelayServer {
    /// Serve `relay` on the port its URL names, with the key kept at `key_file`, letting through
    /// whom `access` does.
    ///
    /// Fails when the key cannot be read or is not the key of the relay's certificate, and when
    /// the port cannot be listened at.
    pub(crate) async fn start(
        relay: &Relay,
        key_file: &Path,
        access: Arc<RelayAccess>,
    ) -> Result<Self, NotServed> {
        let key = |reason: String| NotServed::Key { reason };
        let pair = RelayKey::open(key_file).map_err(|error| key(error.to_string()))?;
        let cert = parse_certificate(&relay.certificate).map_err(key)?;
        let tls = hybrid_server()
            .with_no_client_auth()
            .with_single_cert(vec![cert], pair.private_key_der())
            .map_err(|error| key(error.to_string()))?;
        let listener = listen(&relay.url).await?;
        let stop = CancellationToken::new();
        let task = tokio::spawn(serve(
            listener,
            service(&relay.url, access),
            TlsConfig::new(Arc::new(tls)),
            stop.clone(),
        ));
        Ok(Self { stop, task })
    }

    /// Stop taking connections, close the relay's clients, and wait until it has stopped; a
    /// panic in it is raised again, so that closing the link reports it.
    pub(crate) async fn shutdown(self) {
        self.stop.cancel();
        if let Err(error) = self.task.await
            && error.is_panic()
        {
            std::panic::resume_unwind(error.into_panic());
        }
    }
}

/// The relay service for `url`: relay protocol V3 and later, whose handshakes cover the URL, and
/// the `/ping` that endpoints measure a relay's latency with.
#[expect(
    clippy::expect_used,
    reason = "a relay URL is an https URL with a host, which the service always takes"
)]
fn service(url: &RelayUrl, access: Arc<RelayAccess>) -> RelayService {
    let mut handlers = Handlers::default();
    handlers.insert(
        (Method::GET, "/ping"),
        Box::new(|_request, response| {
            let body: BytesBody = Box::new(Full::new(Bytes::new()));
            response
                .status(StatusCode::OK)
                .header(ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                .body(body)
                .map_err(|error| Box::new(error) as HyperError)
        }),
    );
    let urls = RelayUrls::new([iroh_relay_url(url)]).expect("a relay URL is supported");
    RelayService::builder()
        .handlers(handlers)
        .access(access)
        .min_protocol_version(ProtocolVersion::V3)
        .relay_urls(urls)
        .build()
        .expect("the service is given its URL")
}

/// A TCP listener on every interface at the port `url` names.
///
/// It is of the address family of the URL's host when that is an IP address, and of both when
/// the host is a name, or of IPv4 where IPv6 is not available.
async fn listen(url: &RelayUrl) -> Result<TcpListener, NotServed> {
    let port = url.port();
    let bind = |address: SocketAddr| TcpListener::bind(address);
    let listened = match url.host() {
        Host::Ipv4(_) => bind((Ipv4Addr::UNSPECIFIED, port).into()).await,
        Host::Ipv6(_) => bind((Ipv6Addr::UNSPECIFIED, port).into()).await,
        Host::Domain(_) => match bind((Ipv6Addr::UNSPECIFIED, port).into()).await {
            Err(error)
                if matches!(
                    error.kind(),
                    ErrorKind::AddrNotAvailable | ErrorKind::Unsupported
                ) =>
            {
                bind((Ipv4Addr::UNSPECIFIED, port).into()).await
            }
            listened => listened,
        },
    };
    listened.map_err(|error| NotServed::Listen {
        reason: format!("port {port}: {error}"),
    })
}

/// Hand each connection `listener` takes to `service` until `stop`, then shut the service down
/// and wait for the connections to end.
async fn serve(
    listener: TcpListener,
    service: RelayService,
    tls: TlsConfig,
    stop: CancellationToken,
) {
    let mut connections = tokio::task::JoinSet::new();
    loop {
        tokio::select! {
            biased;
            () = stop.cancelled() => break,
            Some(ended) = connections.join_next() => {
                if let Err(error) = ended && error.is_panic() {
                    tracing::error!(%error, "a connection to this node's relay panicked");
                }
            }
            accepted = listener.accept() => match accepted {
                Ok((stream, _)) => {
                    let (service, tls) = (service.clone(), tls.clone());
                    connections.spawn(async move {
                        service
                            .handle_connection(stream, Some(tls), ESTABLISH_TIMEOUT)
                            .await;
                    });
                }
                Err(error) => {
                    tracing::debug!(%error, "this node's relay did not take a connection");
                    tokio::select! {
                        () = stop.cancelled() => break,
                        () = tokio::time::sleep(Duration::from_millis(200)) => {}
                    }
                }
            }
        }
    }
    service.shutdown().await;
    connections.shutdown().await;
}
