use serde::{Deserialize, Serialize};
use std::{fmt, ops::Deref, str::FromStr};

/// The name the owner gives a secret, by which configuration refers to it.
///
/// Intent, records and the Log hold only the name; the value stays in a node's secrets store.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub struct SecretName(String);

impl SecretName {
    /// The naming rule, as messages and argument descriptions state it.
    pub const RULE: &str = "letters, digits and underscores";

    /// The validated name.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A secret name outside the naming grammar.
#[derive(Debug, thiserror::Error)]
#[error("secret name must use {rule}: {0}", rule = SecretName::RULE)]
pub struct InvalidSecretName(String);

impl FromStr for SecretName {
    type Err = InvalidSecretName;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        let follows_rule =
            !name.is_empty() && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_');
        if !follows_rule {
            return Err(InvalidSecretName(name.into()));
        }
        Ok(Self(name.into()))
    }
}

impl Deref for SecretName {
    type Target = str;
    fn deref(&self) -> &Self::Target {
        self.as_str()
    }
}

impl fmt::Display for SecretName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl<'de> Deserialize<'de> for SecretName {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?
            .parse()
            .map_err(serde::de::Error::custom)
    }
}

/// Where a secret is kept, which decides the nodes that can use it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SecretScope {
    /// In the Space's control plane, sealed to its members, each of which can use it.
    Space,
    /// On the node it was set on, which alone can use it; it never enters the control plane.
    Local,
}
