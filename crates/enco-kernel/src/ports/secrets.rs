use enco_core::{NodeName, SecretName, SecretScope};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    sync::Arc,
};
use tokio::sync::watch;

/// A node's secrets store, as the readers of secrets see it.
///
/// The store alone opens secrets, and publishes the whole set this node can open whenever it
/// changes. A reader takes the set as it is when it reads, so a value the owner replaces is used
/// from the next read on, without a registration or a restart.
pub trait Secrets: Send + Sync {
    /// Follow the published set; the receiver starts at the latest one.
    fn subscribe(&self) -> watch::Receiver<Arc<OpenSecrets>>;

    /// The set as last published.
    fn current(&self) -> Arc<OpenSecrets> {
        self.subscribe().borrow().clone()
    }
}

/// A channel's sender is a secrets store that publishes what is sent through it.
impl Secrets for watch::Sender<Arc<OpenSecrets>> {
    fn subscribe(&self) -> watch::Receiver<Arc<OpenSecrets>> {
        watch::Sender::subscribe(self)
    }
}

/// What a secrets store publishes: the secrets a node can open, and every record that holds a
/// value, as it stood on the node then.
///
/// Both parts are built by [`OpenSecrets::keep`] alone, so a name is open exactly when one of its
/// rows is [`SecretStanding::Open`].
#[derive(Debug, Default)]
pub struct OpenSecrets {
    open: BTreeMap<SecretName, OpenSecret>,
    listed: Vec<ListedSecret>,
}

impl OpenSecrets {
    /// The secret `name` resolves to on this node; none when no record of the name opened here.
    pub fn get(&self, name: &SecretName) -> Option<&OpenSecret> {
        self.open.get(name)
    }

    /// Every record that holds a value, in the order kept; never a value.
    pub fn listed(&self) -> &[ListedSecret] {
        &self.listed
    }

    /// Add a record that holds a value.
    ///
    /// `opened` is none when this node does not use the record: it is not sealed to this node, or
    /// this node's own secret has the name. Otherwise it is what opening it with this node's key
    /// gave: the value, or why it did not open.
    pub fn keep(
        &mut self,
        name: SecretName,
        version: SecretVersion,
        members: BTreeSet<NodeName>,
        opened: Option<Result<SecretValue, String>>,
    ) {
        let standing = match opened {
            None => SecretStanding::NotUsedHere,
            Some(Ok(value)) => {
                self.open
                    .insert(name.clone(), OpenSecret { value, version });
                SecretStanding::Open
            }
            Some(Err(reason)) => SecretStanding::Unopenable { reason },
        };
        self.listed.push(ListedSecret {
            name,
            scope: version.scope,
            version: version.number,
            members,
            standing,
        });
    }
}

/// A fixed set: each secret is open, and sealed to no member by name.
impl FromIterator<(SecretName, OpenSecret)> for OpenSecrets {
    fn from_iter<I: IntoIterator<Item = (SecretName, OpenSecret)>>(secrets: I) -> Self {
        let mut open = Self::default();
        for (name, OpenSecret { value, version }) in secrets {
            open.keep(name, version, BTreeSet::new(), Some(Ok(value)));
        }
        open
    }
}

/// One record that holds a value, as a node's owner sees it: never the value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ListedSecret {
    /// The secret's name.
    pub name: SecretName,
    /// Where it is kept.
    pub scope: SecretScope,
    /// How often the name was set or removed there.
    pub version: u64,
    /// The members that can open it, in name order.
    pub members: BTreeSet<NodeName>,
    /// How it stands on this node.
    pub standing: SecretStanding,
}

/// How a record that holds a value stands on this node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SecretStanding {
    /// This node resolves the name to it, and its value is in the published set.
    Open,
    /// This node does not use it: it is not sealed to this node, or this node's own secret has
    /// the name.
    NotUsedHere,
    /// This node resolves the name to it, and it does not open with this node's key; readers of
    /// the name go without it until the owner sets it again.
    Unopenable {
        /// What failed.
        reason: String,
    },
}

/// One secret as a node opened it.
#[derive(Debug)]
pub struct OpenSecret {
    /// What transport and child processes are given.
    pub value: SecretValue,
    /// Which of the name's values this is.
    pub version: SecretVersion,
}

/// Which of a name's values a node resolves the name to; it differs whenever the value may.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SecretVersion {
    /// Where the secret is kept.
    pub scope: SecretScope,
    /// Counts how often the name was set or removed in that scope, so it never repeats there.
    pub number: u64,
}

/// A secret's value: text every reader can be given, never serialized, and printed as a
/// placeholder.
///
/// It is never empty and holds no NUL.
pub struct SecretValue(String);

/// Why text cannot be a secret's value.
#[derive(Debug, thiserror::Error)]
pub enum InvalidSecretValue {
    /// It is empty, so output could not be searched for it to redact it.
    #[error("a secret's value cannot be empty")]
    Empty,
    /// It holds NUL, which no process can be given in a variable.
    #[error("a secret's value cannot hold NUL")]
    Nul,
}

impl SecretValue {
    /// Take `value` as a secret, unless it is text a reader could not be given.
    pub fn new(value: String) -> Result<Self, InvalidSecretValue> {
        if value.is_empty() {
            return Err(InvalidSecretValue::Empty);
        }
        if value.contains('\0') {
            return Err(InvalidSecretValue::Nul);
        }
        Ok(Self(value))
    }

    /// The value itself, for the transport or the child process that sends it on.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for SecretValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[secret]")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_is_text_every_reader_can_be_given() {
        assert!(matches!(
            SecretValue::new(String::new()),
            Err(InvalidSecretValue::Empty)
        ));
        assert!(matches!(
            SecretValue::new("to\0ken".into()),
            Err(InvalidSecretValue::Nul)
        ));
        // Lines and blanks are part of a value: a key in PEM form is one.
        let key = "-----BEGIN KEY-----\n a b\n-----END KEY-----\n";
        assert_eq!(SecretValue::new(key.into()).unwrap().expose(), key);
    }
}
