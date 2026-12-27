//! The environment variables registered for the processes Enco starts on a node, as they are told.
use crate::{Scope, SecretName};
use serde::{Deserialize, Serialize};
use std::{fmt, str::FromStr};

/// The name of an environment variable, which every shell can refer to.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub struct VariableName(String);

/// A variable name outside the naming rule.
#[derive(Debug, thiserror::Error)]
#[error("variable name must use {rule}: {0}", rule = VariableName::RULE)]
pub struct InvalidVariableName(String);

impl FromStr for VariableName {
    type Err = InvalidVariableName;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        let mut characters = name.chars();
        let starts = characters
            .next()
            .is_some_and(|first| first.is_ascii_alphabetic() || first == '_');
        if starts
            && characters.all(|character| character.is_ascii_alphanumeric() || character == '_')
        {
            Ok(Self(name.into()))
        } else {
            Err(InvalidVariableName(name.into()))
        }
    }
}

impl VariableName {
    /// The naming rule, as messages state it.
    pub const RULE: &str = "letters, digits and underscores, not starting with a digit";

    /// The validated name.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for VariableName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl<'de> Deserialize<'de> for VariableName {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?
            .parse()
            .map_err(serde::de::Error::custom)
    }
}

/// One registered variable as status and a Round's composer are told of it: never a secret's
/// value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Variable {
    /// The variable's name.
    pub name: VariableName,
    /// What a process is given for it.
    pub value: VariableValue,
    /// Whose `env` table sets it: the Space's `config.toml`, or the node's own `node/config.toml`.
    pub origin: Scope,
}

/// What a process is given for a registered variable, without a secret's value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum VariableValue {
    /// This text, as registered.
    Text(String),
    /// The value of the secret with this name.
    Secret(SecretName),
    /// Nothing: the variable names this secret, which the node cannot open, so the process runs
    /// without the variable.
    Unset(SecretName),
}
