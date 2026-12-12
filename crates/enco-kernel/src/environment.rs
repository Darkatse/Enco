//! The environment variables registered for the processes Enco starts on a node: the `env` table.
//!
//! The kernel parses the table, pins it for each Round and describes it to the composer. It
//! starts no process and reads no process environment: the host sets the variables, on top of
//! the environment it inherited.
use crate::{ConfigTable, OpenSecrets, SecretValue, SettingsError};
use enco_core::SecretName;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, fmt, str::FromStr};

/// One entry per variable: `[env]`. `NAME = "text"` sets the text, and
/// `NAME = { secret = "<name>" }` the value of a secret.
pub const ENV_TABLE: ConfigTable = ConfigTable::Named("env");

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

/// The variables the `env` table registers, each with what it is set to.
///
/// Parsing is its only constructor, so every text it holds can be set on a process.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Environment {
    variables: BTreeMap<VariableName, Declared>,
}

/// What the table sets a variable to.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Declared {
    /// This text, which holds no NUL.
    Text(String),
    /// The value of this secret.
    Secret(SecretName),
}

/// The table's other form of an entry: `{ secret = "<name>" }`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SecretEntry {
    secret: SecretName,
}

/// What a process started on this node is given for one registered variable.
#[derive(Debug, Clone, Copy)]
pub enum Given<'a> {
    /// The registered text.
    Text(&'a str),
    /// The value of a secret this node has open.
    Secret {
        /// The secret the variable names.
        name: &'a SecretName,
        /// Its value, which the process is given and no record or output may hold.
        value: &'a SecretValue,
    },
    /// Nothing: the variable names a secret this node cannot open, so the process runs without
    /// the variable.
    Unset {
        /// The secret the variable names.
        secret: &'a SecretName,
    },
}

/// One registered variable as status and a Round's composer are told of it: never a secret's
/// value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Variable {
    /// The variable's name.
    pub name: VariableName,
    /// What a process is given for it.
    pub value: VariableValue,
}

/// What a process is given for a registered variable, without a secret's value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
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

impl Environment {
    /// Parse the `env` table of `document`; a document without one registers no variable.
    pub fn from_document(document: &Value) -> Result<Self, SettingsError> {
        let table = ENV_TABLE.name();
        let entries: BTreeMap<String, Value> =
            crate::parse_table::<Option<_>>(document, table)?.unwrap_or_default();
        let mut variables = BTreeMap::new();
        for (name, value) in entries {
            let entry = format!("{table}.{name}");
            let name: VariableName = name
                .parse()
                .map_err(|error| SettingsError::new(&entry, error))?;
            let declared = match value {
                Value::String(text) if text.contains('\0') => {
                    return Err(SettingsError::new(entry, "a value cannot hold NUL"));
                }
                Value::String(text) => Declared::Text(text),
                value @ Value::Object(_) => serde_json::from_value(value)
                    .map(|SecretEntry { secret }| Declared::Secret(secret))
                    .map_err(|error| SettingsError::new(&entry, error))?,
                _ => {
                    return Err(SettingsError::new(
                        entry,
                        "expected a string or { secret = \"<name>\" }",
                    ));
                }
            };
            variables.insert(name, declared);
        }
        Ok(Self { variables })
    }

    /// Each variable with what a process started now is given for it, in name order.
    ///
    /// A variable that names a secret is set only while `open` holds that secret.
    pub fn given<'a>(
        &'a self,
        open: &'a OpenSecrets,
    ) -> impl Iterator<Item = (&'a VariableName, Given<'a>)> {
        self.variables.iter().map(|(variable, declared)| {
            let given = match declared {
                Declared::Text(text) => Given::Text(text),
                Declared::Secret(name) => match open.get(name) {
                    Some(secret) => Given::Secret {
                        name,
                        value: &secret.value,
                    },
                    None => Given::Unset { secret: name },
                },
            };
            (variable, given)
        })
    }

    /// Each variable as it is described given the secrets `open` holds, in name order.
    pub fn describe(&self, open: &OpenSecrets) -> Vec<Variable> {
        self.given(open)
            .map(|(name, given)| Variable {
                name: name.clone(),
                value: match given {
                    Given::Text(text) => VariableValue::Text(text.into()),
                    Given::Secret { name, .. } => VariableValue::Secret(name.clone()),
                    Given::Unset { secret } => VariableValue::Unset(secret.clone()),
                },
            })
            .collect()
    }

    /// Each variable that names a secret, with the secret, in name order.
    pub fn secrets(&self) -> impl Iterator<Item = (&VariableName, &SecretName)> {
        self.variables
            .iter()
            .filter_map(|(variable, declared)| match declared {
                Declared::Text(_) => None,
                Declared::Secret(secret) => Some((variable, secret)),
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{OpenSecret, SecretVersion};
    use enco_core::SecretScope;
    use serde_json::json;

    fn open(name: &str, value: &str) -> OpenSecrets {
        let secret = OpenSecret {
            value: SecretValue::new(value.into()).unwrap(),
            version: SecretVersion {
                scope: SecretScope::Space,
                number: 1,
            },
        };
        [(name.parse().unwrap(), secret)].into_iter().collect()
    }

    #[test]
    fn an_entry_is_text_or_names_a_secret_and_a_secret_that_is_not_open_leaves_it_unset() {
        let environment = Environment::from_document(&json!({ "env": {
            "PATH": "/opt/bin:/usr/bin",
            "TOKEN": { "secret": "service_token" },
            "_OTHER2": { "secret": "absent" },
        } }))
        .unwrap();
        let open = open("service_token", "hunter2");
        let given: Vec<_> = environment
            .given(&open)
            .map(|(name, given)| {
                let value = match given {
                    Given::Text(text) => Some(text),
                    Given::Secret { value, .. } => Some(value.expose()),
                    Given::Unset { .. } => None,
                };
                (name.as_str(), value)
            })
            .collect();
        assert_eq!(
            given,
            [
                ("PATH", Some("/opt/bin:/usr/bin")),
                ("TOKEN", Some("hunter2")),
                ("_OTHER2", None),
            ]
        );
        let described: Vec<_> = environment
            .describe(&open)
            .into_iter()
            .map(|variable| serde_json::to_value(variable.value).unwrap())
            .collect();
        assert_eq!(
            described,
            [
                json!({ "kind": "text", "value": "/opt/bin:/usr/bin" }),
                json!({ "kind": "secret", "value": "service_token" }),
                json!({ "kind": "unset", "value": "absent" }),
            ]
        );
        let secrets: Vec<_> = environment
            .secrets()
            .map(|(variable, secret)| (variable.as_str(), secret.as_str()))
            .collect();
        assert_eq!(secrets, [("TOKEN", "service_token"), ("_OTHER2", "absent")]);
    }

    #[test]
    fn a_document_without_the_table_registers_no_variable() {
        let environment = Environment::from_document(&json!({})).unwrap();
        assert_eq!(environment, Environment::default());
    }

    #[test]
    fn entries_that_cannot_be_set_on_a_process_are_refused_and_name_the_entry() {
        for (entry, value) in [
            ("1PATH", json!("x")),
            ("MY-VAR", json!("x")),
            ("", json!("x")),
            ("NUL", json!("a\0b")),
            ("NUMBER", json!(1)),
            ("LIST", json!(["a"])),
            ("UNKNOWN_KEY", json!({ "secret": "name", "value": "x" })),
            ("NO_SECRET", json!({})),
            ("BAD_SECRET", json!({ "secret": "not a name" })),
        ] {
            let error =
                Environment::from_document(&json!({ "env": { entry: value } })).expect_err(entry);
            assert_eq!(error.table, format!("env.{entry}"));
        }
    }
}
