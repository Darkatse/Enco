use crate::NodeId;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, fmt, ops::Deref, str::FromStr};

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

/// A secret's name as it is recorded: the Space's by the control plane, a node's own by that node.
///
/// The name holds a value while `sealed` is present.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SecretRecord {
    /// The secret's name.
    pub name: SecretName,
    /// How often the name was set or removed, so a version never repeats; one after the first set.
    pub version: u64,
    /// The value, sealed to the nodes that can open it; none once it was removed.
    pub sealed: Option<Sealed>,
}

impl SecretRecord {
    /// The record of `name` once it is given the value `sealed`; `earlier` is its record until
    /// then, none for a name never set.
    pub fn given(name: SecretName, sealed: Sealed, earlier: Option<&Self>) -> Self {
        Self::after(earlier, name, Some(sealed))
    }

    /// This record once its value is removed; none when it holds none to remove.
    ///
    /// The removal counts as a version, so the name's next value never has one seen before.
    pub fn removed(&self) -> Option<Self> {
        self.sealed.as_ref()?;
        Some(Self::after(Some(self), self.name.clone(), None))
    }

    /// The record of `name` that takes the place of `earlier`, one version later.
    fn after(earlier: Option<&Self>, name: SecretName, sealed: Option<Sealed>) -> Self {
        Self {
            name,
            version: earlier.map_or(1, |earlier| earlier.version + 1),
            sealed,
        }
    }
}

/// A value sealed to some nodes: one ciphertext each of them can open.
///
/// The node that sets the value seals it once, and whoever records it keeps the ciphertext as it
/// is. Sealing is randomized, so two sealings of one value differ.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Sealed {
    /// The nodes that can open it.
    pub to: BTreeSet<NodeId>,
    /// The sealed value, in the text form only a secrets store reads.
    pub ciphertext: String,
}
