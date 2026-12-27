use crate::{NodeId, Relay};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, fmt, net::SocketAddr, ops::Deref, str::FromStr};

/// The name the owner gives a node of the Space, by which configuration names it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub struct NodeName(String);

impl NodeName {
    /// The naming rule, as messages and argument descriptions state it; plugin names share it.
    pub const RULE: &str = crate::name::RULE;

    /// The validated name.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A node name outside the naming grammar.
#[derive(Debug, thiserror::Error)]
#[error("node name must use {rule}: {0}", rule = NodeName::RULE)]
pub struct InvalidNodeName(String);

impl FromStr for NodeName {
    type Err = InvalidNodeName;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        if !crate::name::follows_rule(name) {
            return Err(InvalidNodeName(name.into()));
        }
        Ok(Self(name.into()))
    }
}

impl Deref for NodeName {
    type Target = str;
    fn deref(&self) -> &Self::Target {
        self.as_str()
    }
}

impl fmt::Display for NodeName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl<'de> Deserialize<'de> for NodeName {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?
            .parse()
            .map_err(serde::de::Error::custom)
    }
}

/// The nodes one configuration entry names, in the owner's order: at least one, each once.
///
/// What the names mean, and whether each is a member of the Space, is for the entry's owner and
/// for admission to say.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "Vec<NodeName>")]
pub struct Nodes(Vec<NodeName>);

/// A list of nodes that names none, or one node more than once.
#[derive(Debug, thiserror::Error)]
pub enum InvalidNodes {
    /// No node is named.
    #[error("nodes must name at least one node")]
    Empty,
    /// A node is named more than once.
    #[error("nodes names {0} more than once")]
    Repeated(NodeName),
}

impl TryFrom<Vec<NodeName>> for Nodes {
    type Error = InvalidNodes;

    fn try_from(names: Vec<NodeName>) -> Result<Self, Self::Error> {
        if names.is_empty() {
            return Err(InvalidNodes::Empty);
        }
        let mut seen = BTreeSet::new();
        match names.iter().find(|name| !seen.insert(*name)) {
            Some(repeated) => Err(InvalidNodes::Repeated(repeated.clone())),
            None => Ok(Self(names)),
        }
    }
}

impl Nodes {
    /// The node named first.
    pub fn first(&self) -> &NodeName {
        &self.0[0]
    }

    /// Whether `node` is among those named.
    pub fn contains(&self, node: &NodeName) -> bool {
        self.0.contains(node)
    }

    /// The named nodes, in the owner's order.
    pub fn iter(&self) -> std::slice::Iter<'_, NodeName> {
        self.0.iter()
    }
}

impl Serialize for Nodes {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

/// A node of the Space by its identity, with the name the Space knows it by.
///
/// Neither changes while the node is a member.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct NodeRef {
    /// The node's identity, which records and the link name it by.
    pub id: NodeId,
    /// The node's name in the Space.
    pub name: NodeName,
}

/// One member of a Space, as its control plane records it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Member {
    /// The node's identity.
    pub node: NodeId,
    /// The node's name in the Space.
    pub name: NodeName,
    /// What it is a member for; serialized, its fields sit directly beside the others.
    #[serde(flatten)]
    pub kind: MemberKind,
    /// What the node proves itself with on a connection to another member.
    pub identity_key: IdentityKey,
    /// What the other members address the node's end of a connection by.
    pub endpoint: EndpointId,
    /// Where the other members can dial the node.
    pub addresses: Addresses,
    /// The relay this member runs for the Space, when it runs one.
    pub relay: Option<Relay>,
}

/// What a node is a member of its Space for. It stays the same for as long as the node is one.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MemberKind {
    /// A full node: it runs Sessions, so it has a copy of every tree and opens the Space's
    /// secrets.
    Full {
        /// What the Space's secrets are sealed with so that this node can open them.
        sealing_key: SealingKey,
        /// Whether its machine is there all the time.
        uptime: Uptime,
    },
    /// A witness: it takes part in what the Space decides and does nothing else, and is expected
    /// to be there all the time.
    Witness,
}

impl MemberKind {
    /// A full node that receives secrets with `sealing_key`: always on, until it declares
    /// otherwise.
    pub fn full(sealing_key: SealingKey) -> Self {
        Self::Full {
            sealing_key,
            uptime: Uptime::AlwaysOn,
        }
    }
}

/// Whether the machine of a full node is there all the time, as the owner says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Uptime {
    /// It is, so losing contact with it means that something went wrong.
    AlwaysOn,
    /// It is not, such as a laptop: losing contact with it is nothing out of the ordinary.
    OftenOffline,
}

/// A member that is a full node, with what only such a one has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FullMember<'a> {
    /// The node's identity.
    pub node: NodeId,
    /// The node's name in the Space.
    pub name: &'a NodeName,
    /// What the Space's secrets are sealed with so that this node can open them.
    pub sealing_key: &'a SealingKey,
    /// Whether its machine is there all the time.
    pub uptime: Uptime,
}

impl Member {
    /// The member as a full node; none when it is a witness.
    ///
    /// Whoever looks for a node that does something for Sessions, or that holds what they need,
    /// asks this of the members.
    pub fn as_full(&self) -> Option<FullMember<'_>> {
        match &self.kind {
            MemberKind::Full {
                sealing_key,
                uptime,
            } => Some(FullMember {
                node: self.node,
                name: &self.name,
                sealing_key,
                uptime: *uptime,
            }),
            MemberKind::Witness => None,
        }
    }
}

/// Where the other members can dial a node directly: socket addresses that share one port in
/// each address family; none when they cannot.
///
/// A node has one port in each family: it listens there and answers from there, whichever of
/// its addresses was dialed. Its addresses say at which IP addresses that port is reached, so
/// one at another port would reach nothing that answers, and a value holds none.
///
/// An address is held in one spelling: an IPv4 address written as an IPv6 one,
/// `[::ffff:203.0.113.7]:4433`, is the IPv4 address `203.0.113.7:4433`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Deserialize)]
#[serde(try_from = "BTreeSet<SocketAddr>")]
pub struct Addresses(BTreeSet<SocketAddr>);

/// Socket addresses that are not where one node can be dialed.
#[derive(Debug, thiserror::Error)]
pub enum InvalidAddresses {
    /// An address names no IP address or no port, so nothing can be dialed there.
    #[error("{0} is not an address to dial: it needs an IP address and a port of its own")]
    Undialable(SocketAddr),
    /// Addresses of one address family name more than one port.
    #[error("a node's addresses of one address family share one port, and these name {ports:?}")]
    Ports {
        /// The ports named in that family.
        ports: BTreeSet<u16>,
    },
}

impl TryFrom<BTreeSet<SocketAddr>> for Addresses {
    type Error = InvalidAddresses;

    fn try_from(addresses: BTreeSet<SocketAddr>) -> Result<Self, Self::Error> {
        Self::new(addresses)
    }
}

impl Addresses {
    /// The addresses `addresses`.
    ///
    /// Fails when one of them has the unspecified IP address or port zero, and when two of one
    /// address family differ in their port.
    pub fn new(addresses: impl IntoIterator<Item = SocketAddr>) -> Result<Self, InvalidAddresses> {
        let canonical =
            |address: SocketAddr| SocketAddr::new(address.ip().to_canonical(), address.port());
        let addresses: BTreeSet<_> = addresses.into_iter().map(canonical).collect();
        let undialable =
            |address: &&SocketAddr| address.ip().is_unspecified() || address.port() == 0;
        if let Some(address) = addresses.iter().find(undialable) {
            return Err(InvalidAddresses::Undialable(*address));
        }
        for family in [SocketAddr::is_ipv4, SocketAddr::is_ipv6] {
            let ports: BTreeSet<_> = addresses
                .iter()
                .filter(|address| family(address))
                .map(SocketAddr::port)
                .collect();
            if ports.len() > 1 {
                return Err(InvalidAddresses::Ports { ports });
            }
        }
        Ok(Self(addresses))
    }

    /// Whether the node declares no address, so that no other member dials it directly.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The addresses, in order.
    pub fn iter(&self) -> impl Iterator<Item = SocketAddr> + '_ {
        self.0.iter().copied()
    }

    /// The node's port for IPv4; none when it declares no IPv4 address.
    pub fn ipv4_port(&self) -> Option<u16> {
        self.port(SocketAddr::is_ipv4)
    }

    /// The node's port for IPv6; none when it declares no IPv6 address.
    pub fn ipv6_port(&self) -> Option<u16> {
        self.port(SocketAddr::is_ipv6)
    }

    fn port(&self, family: fn(&SocketAddr) -> bool) -> Option<u16> {
        let declared = self.0.iter().find(|address| family(address));
        declared.map(SocketAddr::port)
    }
}

impl Serialize for Addresses {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

/// The public half of the key pair a member receives secrets with, as text.
///
/// Its format belongs to the secrets store, which alone reads it; here it is carried as it is.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SealingKey(String);

impl SealingKey {
    /// The key written as `text`, which only a secrets store checks.
    pub fn new(text: String) -> Self {
        Self(text)
    }

    /// The key as text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The public half of the key pair a member proves itself with on a connection, as text.
///
/// Its format, which names the key's algorithm, belongs to the link between the nodes, which
/// alone reads it; here it is carried as it is.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct IdentityKey(String);

impl IdentityKey {
    /// The key written as `text`, which only a link checks.
    pub fn new(text: String) -> Self {
        Self(text)
    }

    /// The key as text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The key the other members address a member's end of a connection by, as text.
///
/// It only says where a connection goes: who is on its other end is what the member's
/// [`IdentityKey`] proves. Its format belongs to the link between the nodes, which alone reads
/// it; here it is carried as it is.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct EndpointId(String);

impl EndpointId {
    /// The key written as `text`, which only a link checks.
    pub fn new(text: String) -> Self {
        Self(text)
    }

    /// The key as text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(names: &[&str]) -> Vec<NodeName> {
        names.iter().map(|name| name.parse().unwrap()).collect()
    }

    #[test]
    fn nodes_refuse_an_empty_list_and_a_repeated_name() {
        assert!(matches!(
            Nodes::try_from(names(&[])),
            Err(InvalidNodes::Empty)
        ));
        assert!(matches!(
            Nodes::try_from(names(&["vps", "mac", "vps"])),
            Err(InvalidNodes::Repeated(name)) if name.as_str() == "vps"
        ));
        let nodes = Nodes::try_from(names(&["vps", "mac"])).unwrap();
        assert_eq!(nodes.first().as_str(), "vps");
    }

    #[test]
    fn addresses_are_dialable_and_share_one_port_in_each_family() {
        let declared = |addresses: &[&str]| {
            Addresses::new(addresses.iter().map(|address| address.parse().unwrap()))
        };
        let both = declared(&[
            "203.0.113.7:4433",
            "198.51.100.2:4433",
            "[2001:db8::7]:4434",
        ])
        .unwrap();
        assert_eq!(
            (both.ipv4_port(), both.ipv6_port()),
            (Some(4433), Some(4434))
        );
        let none = declared(&[]).unwrap();
        assert_eq!((none.ipv4_port(), none.ipv6_port()), (None, None));
        assert!(matches!(
            declared(&["203.0.113.7:4433", "203.0.113.7:4434"]),
            Err(InvalidAddresses::Ports { ports }) if ports == BTreeSet::from([4433, 4434])
        ));
        for undialable in ["0.0.0.0:4433", "[::]:4433", "203.0.113.7:0"] {
            assert!(matches!(
                declared(&[undialable]),
                Err(InvalidAddresses::Undialable(address)) if address.to_string() == undialable
            ));
        }
        // An IPv4 address written as an IPv6 one is that IPv4 address, under the same rules.
        let mapped = declared(&["[::ffff:203.0.113.7]:4433", "203.0.113.7:4433"]).unwrap();
        assert_eq!(
            mapped.iter().collect::<Vec<_>>(),
            ["203.0.113.7:4433".parse().unwrap()]
        );
        assert_eq!((mapped.ipv4_port(), mapped.ipv6_port()), (Some(4433), None));
        assert!(matches!(
            declared(&["203.0.113.7:4433", "[::ffff:198.51.100.2]:4434"]),
            Err(InvalidAddresses::Ports { ports }) if ports == BTreeSet::from([4433, 4434])
        ));
        assert!(matches!(
            declared(&["[::ffff:0.0.0.0]:4433"]),
            Err(InvalidAddresses::Undialable(address)) if address.to_string() == "0.0.0.0:4433"
        ));
        // What a database or another node holds is checked as it is read.
        assert!(serde_json::from_str::<Addresses>(r#"["[::1]:1","[::2]:2"]"#).is_err());
    }
}
