//! A node's own registrations, and how a registration of either scope is named.
use crate::{
    ContentHash, DateTime, Initiator, Instructions, NodeId, NodeName, RegistrationId, Scope, Utc,
};
use serde::{Deserialize, Serialize};
use std::{fmt, str::FromStr};

/// A registration of one node's own intent: the node, and the number the node counted it under.
///
/// It is read on that node alone: nothing the control plane records refers to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct NodeRegistrationId {
    /// The node whose intent it registers.
    pub node: NodeId,
    /// Its position among that node's own registrations, which the node counts from one.
    pub number: u64,
}

/// A registration of one node's own intent as the owner and the Agent name it, written
/// `<node>:<number>`, such as `mac:3`.
///
/// The name is how a node is spoken of, and [`NodeRegistrationId`] is what is recorded.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct NodeRegistrationRef {
    /// The node's name in the Space.
    pub node: NodeName,
    /// The registration's number among that node's own.
    pub number: u64,
}

impl fmt::Display for NodeRegistrationRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.node, self.number)
    }
}

impl Serialize for NodeRegistrationRef {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

/// One registration as the owner and the Agent name it, in either scope.
///
/// Its text form is a Space registration's number, such as `7`, or `<node>:<number>` for a
/// registration of that node's own intent, such as `mac:3`. JSON writes the first as a number
/// and the second as a string.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
#[serde(untagged)]
pub enum RegistrationRef {
    /// A registration of the Space's intent.
    Space(RegistrationId),
    /// A registration of one node's own intent.
    Node(NodeRegistrationRef),
}

impl RegistrationRef {
    /// How a registration is written, as messages and argument descriptions state it.
    pub const FORM: &str = "a number for a registration of the paths every node shares, such as 7, or <node>:<number> for one of that node's own paths, such as mac:3";

    /// Whose intent the registration is of, which decides the units it holds.
    pub fn scope(&self) -> Scope {
        match self {
            Self::Space(_) => Scope::Space,
            Self::Node(_) => Scope::Node,
        }
    }
}

impl From<RegistrationId> for RegistrationRef {
    fn from(registration: RegistrationId) -> Self {
        Self::Space(registration)
    }
}

impl From<NodeRegistrationRef> for RegistrationRef {
    fn from(registration: NodeRegistrationRef) -> Self {
        Self::Node(registration)
    }
}

/// A text that names no registration.
#[derive(Debug, thiserror::Error)]
#[error("{0} is not a registration; write {form}", form = RegistrationRef::FORM)]
pub struct InvalidRegistrationRef(String);

impl FromStr for RegistrationRef {
    type Err = InvalidRegistrationRef;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let invalid = || InvalidRegistrationRef(text.into());
        match text.split_once(':') {
            None => text
                .parse()
                .map(|number| Self::Space(RegistrationId(number)))
                .map_err(|_| invalid()),
            Some((node, number)) => Ok(Self::Node(NodeRegistrationRef {
                node: node.parse().map_err(|_| invalid())?,
                number: number.parse().map_err(|_| invalid())?,
            })),
        }
    }
}

impl fmt::Display for RegistrationRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Space(registration) => registration.fmt(f),
            Self::Node(registration) => registration.fmt(f),
        }
    }
}

impl<'de> Deserialize<'de> for RegistrationRef {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Written;
        impl serde::de::Visitor<'_> for Written {
            type Value = RegistrationRef;
            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str(RegistrationRef::FORM)
            }
            fn visit_u64<E: serde::de::Error>(self, number: u64) -> Result<RegistrationRef, E> {
                Ok(RegistrationRef::Space(RegistrationId(number)))
            }
            fn visit_str<E: serde::de::Error>(self, text: &str) -> Result<RegistrationRef, E> {
                text.parse().map_err(E::custom)
            }
        }
        deserializer.deserialize_any(Written)
    }
}

impl schemars::JsonSchema for RegistrationRef {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "RegistrationRef".into()
    }

    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        let mut space = generator.subschema_for::<RegistrationId>();
        space.insert(
            "description".into(),
            "The number of a registration of the paths every node shares.".into(),
        );
        schemars::json_schema!({
            "anyOf": [
                space,
                {
                    "type": "string",
                    "description": "<node>:<number>, a registration of that node's own paths, such as mac:3."
                }
            ]
        })
    }
}

/// A node's registered configuration document, `node/config.toml`.
#[derive(Debug, Clone, PartialEq)]
pub struct NodeConfiguration {
    /// Content address of the exact file, including comments.
    pub source: ContentHash,
    /// Complete configuration content; what it declares is derived by the tables' owners.
    pub document: serde_json::Value,
}

/// What one registration does to a unit of a node's intent, which the node may hold or lack.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum NodeChange<T> {
    /// It leaves the unit as registered.
    #[default]
    Unchanged,
    /// It registers this content for the unit, the first or in place of another.
    Content(T),
    /// It removes the unit's registered content.
    Removed,
}

impl<T> NodeChange<T> {
    /// Whether the registration leaves the unit as registered.
    pub fn is_unchanged(&self) -> bool {
        matches!(self, Self::Unchanged)
    }

    /// What the unit holds once the registration stands, when the registration changes it:
    /// nothing inside where it removes the unit.
    pub fn left(&self) -> Option<Option<&T>> {
        match self {
            Self::Unchanged => None,
            Self::Content(content) => Some(Some(content)),
            Self::Removed => Some(None),
        }
    }
}

/// One accepted change to a node's own intent, which that node commits by itself.
///
/// Text is not built or tried, and the configuration holds only tables that concern the node
/// alone, so nothing here is on trial: what is registered is what the node runs.
#[derive(Debug, Clone, PartialEq)]
pub struct NodeRegistration {
    /// The node, and the registration's number among its own.
    pub id: NodeRegistrationId,
    /// Caller responsible for this accepted change.
    pub initiator: Initiator,
    /// The latest Space registration the node had followed when it committed this one; none
    /// before the node's first.
    ///
    /// With the number, it orders the registrations of both scopes as the node committed them.
    pub followed: Option<RegistrationId>,
    /// What it does to `node/config.toml`.
    pub configuration: NodeChange<NodeConfiguration>,
    /// What it does to `node/AGENTS.md`.
    pub instructions: NodeChange<Instructions>,
    /// Observation time for display.
    pub created_at: DateTime<Utc>,
}

#[cfg(test)]
mod tests {
    use super::RegistrationRef;
    use crate::RegistrationId;
    use serde_json::json;

    #[test]
    fn a_registration_is_written_as_a_number_or_as_a_node_and_a_number() {
        let space: RegistrationRef = serde_json::from_value(json!(7)).unwrap();
        assert_eq!(space, RegistrationRef::Space(RegistrationId(7)));
        assert_eq!(serde_json::to_value(&space).unwrap(), json!(7));
        assert_eq!("7".parse::<RegistrationRef>().unwrap(), space);

        let node: RegistrationRef = serde_json::from_value(json!("mac:3")).unwrap();
        assert!(matches!(
            &node,
            RegistrationRef::Node(named) if named.node.as_str() == "mac" && named.number == 3
        ));
        assert_eq!(serde_json::to_value(&node).unwrap(), json!("mac:3"));
        assert_eq!(node.to_string(), "mac:3");

        for text in [
            "",
            "mac",
            "mac:",
            ":3",
            "mac:three",
            "Mac:3",
            "mac:3:4",
            "-7",
        ] {
            assert!(text.parse::<RegistrationRef>().is_err(), "{text}");
        }
    }
}
