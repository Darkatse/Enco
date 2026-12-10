use crate::NodeId;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, fmt, ops::Deref, str::FromStr};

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

/// One member of a Space, as its control plane records it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Member {
    /// The node's identity.
    pub node: NodeId,
    /// The node's name in the Space.
    pub name: NodeName,
    /// What the Space's secrets are sealed with so that this node can open them.
    pub sealing_key: SealingKey,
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
}
