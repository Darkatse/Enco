//! What a history request asks for: a page of registrations, or a comparison of two sides.
use super::content::Side;
use enco_core::{NodeRegistrationRef, RegistrationId, RegistrationRef};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// How many registrations one page of the history lists.
pub const HISTORY_PAGE_SIZE: usize = 20;

const HOME: &str = "home";
const REGISTERED: &str = "registered";
const SIDE: &str = "a side is a registration, \"registered\" or \"home\"";

/// One side of a comparison: what a registration accepted, what is registered now, or what
/// the home holds now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HistoryPoint {
    /// The intent a registration accepted, in that registration's scope.
    Registration(RegistrationRef),
    /// What is registered now: the latest registration of each scope.
    Registered,
    /// The files in the home now.
    Home,
}

impl HistoryPoint {
    /// This side within the Space's intent, whose latest registration is `latest`.
    ///
    /// None when the side is a registration of a node's own intent, which holds no such unit.
    pub(super) fn in_space(&self, latest: RegistrationId) -> Option<Side<RegistrationId>> {
        match self {
            Self::Registration(RegistrationRef::Space(id)) => Some(Side::Registration(*id)),
            Self::Registration(RegistrationRef::Node(_)) => None,
            Self::Registered => Some(Side::Registration(latest)),
            Self::Home => Some(Side::Home),
        }
    }

    /// This side within the node's own intent, whose latest registration is `latest`, if it
    /// has registered any.
    ///
    /// None when the side is a registration of the Space's intent.
    pub(super) fn in_node(
        &self,
        latest: Option<&NodeRegistrationRef>,
    ) -> Option<Side<NodeRegistrationRef>> {
        match self {
            Self::Registration(RegistrationRef::Node(registration)) => {
                Some(Side::Registration(registration.clone()))
            }
            Self::Registration(RegistrationRef::Space(_)) => None,
            Self::Registered => Some(latest.cloned().map_or(Side::Nothing, Side::Registration)),
            Self::Home => Some(Side::Home),
        }
    }
}

impl std::fmt::Display for HistoryPoint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Registration(registration) => registration.fmt(f),
            Self::Registered => f.write_str(REGISTERED),
            Self::Home => f.write_str(HOME),
        }
    }
}

impl std::str::FromStr for HistoryPoint {
    type Err = &'static str;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            HOME => Ok(Self::Home),
            REGISTERED => Ok(Self::Registered),
            registration => registration
                .parse()
                .map(Self::Registration)
                .map_err(|_| SIDE),
        }
    }
}

impl JsonSchema for HistoryPoint {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "HistoryPoint".into()
    }

    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "anyOf": [
                generator.subschema_for::<RegistrationRef>(),
                {
                    "type": "string",
                    "enum": [REGISTERED],
                    "description": "What is registered now: the latest registration of the shared paths and of this node's own."
                },
                { "type": "string", "enum": [HOME], "description": "The files in the home." }
            ]
        })
    }
}

impl Serialize for HistoryPoint {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Registration(registration) => registration.serialize(serializer),
            Self::Registered | Self::Home => serializer.collect_str(self),
        }
    }
}

impl<'de> Deserialize<'de> for HistoryPoint {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Side;
        impl serde::de::Visitor<'_> for Side {
            type Value = HistoryPoint;
            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str(SIDE)
            }
            fn visit_u64<E: serde::de::Error>(self, id: u64) -> Result<HistoryPoint, E> {
                Ok(HistoryPoint::Registration(RegistrationId(id).into()))
            }
            fn visit_str<E: serde::de::Error>(self, value: &str) -> Result<HistoryPoint, E> {
                value.parse().map_err(E::custom)
            }
        }
        deserializer.deserialize_any(Side)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "QueryFields", into = "QueryFields")]
/// What a history request asks for: a page of registrations, or a comparison of two sides.
pub enum HistoryQuery {
    /// A page of registrations, newest first.
    List {
        /// Only registrations older than this one; the newest page when absent.
        before: Option<RegistrationRef>,
    },
    /// The differences between the files of two sides.
    ///
    /// Without `from`, the home is compared with what is registered, and a registration with
    /// the one before it in its scope.
    Compare {
        /// The side the comparison starts from.
        from: Option<HistoryPoint>,
        /// The side the comparison ends at.
        to: HistoryPoint,
    },
}

/// The tool's argument object; a cursor and a comparison cannot be combined.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct QueryFields {
    /// The side the diff starts from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    from: Option<HistoryPoint>,
    /// The side the diff ends at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    to: Option<HistoryPoint>,
    /// List only the registrations older than this one; not used with `from` or `to`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    before: Option<RegistrationRef>,
}

impl JsonSchema for HistoryQuery {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "HistoryQuery".into()
    }

    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        QueryFields::json_schema(generator)
    }
}

impl HistoryQuery {
    /// The one rule for the tool's and the CLI's arguments: a cursor lists, and a side compares.
    pub fn new(
        from: Option<HistoryPoint>,
        to: Option<HistoryPoint>,
        before: Option<RegistrationRef>,
    ) -> Result<Self, &'static str> {
        match (from, to, before) {
            (None, None, before) => Ok(Self::List { before }),
            (from, to, None) => Ok(Self::Compare {
                from,
                to: to.unwrap_or(HistoryPoint::Home),
            }),
            (_, _, Some(_)) => Err("before pages the registration list; omit it when comparing"),
        }
    }
}

impl TryFrom<QueryFields> for HistoryQuery {
    type Error = &'static str;
    fn try_from(fields: QueryFields) -> Result<Self, Self::Error> {
        Self::new(fields.from, fields.to, fields.before)
    }
}

impl From<HistoryQuery> for QueryFields {
    fn from(query: HistoryQuery) -> Self {
        match query {
            HistoryQuery::List { before } => Self {
                from: None,
                to: None,
                before,
            },
            HistoryQuery::Compare { from, to } => Self {
                from,
                to: Some(to),
                before: None,
            },
        }
    }
}
