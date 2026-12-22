//! Binding the link's endpoint: the ports it listens at, for a node that declares addresses, and
//! the protocols it speaks.
//!
//! A member's link and a node that joins bind it the same way.
use crate::{
    joining::JOIN_ALPN, key_exchange::hybrid_only, link::MEMBERS_ALPN, relay::PinnedRelays,
};
use enco_core::{Addresses, NodeId};
use iroh::{Endpoint, RelayMap, RelayMode, RelayProtocolVersion, SecretKey, endpoint::Builder};
use std::{
    collections::BTreeSet,
    net::{Ipv4Addr, Ipv6Addr, SocketAddr},
};

/// Why a link did not bind.
#[derive(Debug, thiserror::Error)]
pub enum BindError {
    /// The member the keys belong to is not among the members the link was given.
    #[error("node {0} is not among the members of the Space")]
    NotAMember(NodeId),
    /// The endpoint could not be bound, for example because a declared port is in use.
    #[error("cannot bind the link's endpoint: {0}")]
    Endpoint(String),
}

/// An endpoint addressed by `key` that speaks both protocols and agrees only on the hybrid key
/// exchange.
///
/// It listens where a node that declares `addresses` is dialed, and reaches relays whose
/// certificates `pinned` trusts, at relay protocol V3 or later. It starts with no relay: the
/// members' records give it the Space's relays.
pub(crate) async fn bound(
    key: SecretKey,
    addresses: &Addresses,
    pinned: &PinnedRelays,
) -> Result<Endpoint, BindError> {
    // An empty builder has no relay and no address lookup.
    let mut builder = Builder::empty()
        .secret_key(key)
        .crypto_provider(hybrid_only())
        .relay_mode(RelayMode::Custom(RelayMap::empty()))
        .min_relay_protocol_version(RelayProtocolVersion::V3)
        .ca_tls_config(pinned.ca_tls_config())
        .alpns(vec![MEMBERS_ALPN.to_vec(), JOIN_ALPN.to_vec()]);
    for socket in listening(addresses) {
        builder = builder
            .bind_addr(socket)
            .map_err(|error| BindError::Endpoint(format!("{error:#}")))?;
    }
    builder
        .bind()
        .await
        .map_err(|error| BindError::Endpoint(format!("{error:#}")))
}

/// The sockets a node that declares `addresses` binds: every interface, at the port it declares
/// in each address family.
///
/// A family in which it declares none is left to the endpoint, which takes a port the system
/// assigns.
fn listening(addresses: &Addresses) -> impl Iterator<Item = SocketAddr> {
    let v4 = addresses
        .ipv4_port()
        .map(|port| (Ipv4Addr::UNSPECIFIED, port).into());
    let v6 = addresses
        .ipv6_port()
        .map(|port| (Ipv6Addr::UNSPECIFIED, port).into());
    v4.into_iter().chain(v6)
}

/// The UDP port the endpoint bound in each address family when the link started.
#[derive(Debug, Clone, Copy)]
pub(crate) struct BoundPorts {
    v4: Option<u16>,
    v6: Option<u16>,
}

impl BoundPorts {
    pub(crate) fn of(endpoint: &Endpoint) -> Self {
        let port = |v4: bool| {
            let mut sockets = endpoint.bound_sockets().into_iter();
            sockets
                .find(|socket| socket.is_ipv4() == v4)
                .map(|socket| socket.port())
        };
        Self {
            v4: port(true),
            v6: port(false),
        }
    }

    /// Whether the endpoint listens at the port of `address`, in its address family.
    pub(crate) fn binds(self, address: SocketAddr) -> bool {
        let bound = match address {
            SocketAddr::V4(_) => self.v4,
            SocketAddr::V6(_) => self.v6,
        };
        bound == Some(address.port())
    }

    /// The ports `declared` names that the endpoint does not listen at, in ascending order.
    pub(crate) fn unbound(self, declared: &Addresses) -> Vec<u16> {
        let v4 = declared.ipv4_port().filter(|&port| self.v4 != Some(port));
        let v6 = declared.ipv6_port().filter(|&port| self.v6 != Some(port));
        let ports: BTreeSet<_> = v4.into_iter().chain(v6).collect();
        ports.into_iter().collect()
    }
}
