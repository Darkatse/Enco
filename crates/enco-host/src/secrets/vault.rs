//! The vault: the one owner that writes secrets, opens them and publishes the open set.
use super::{SealError, keys, sealing};
use crate::{
    key_file::KeyError,
    limits::SECRET_VALUE_MAX_BYTES,
    store::{SqliteStore, StoredSecrets},
};
use age::pq::Identity;
use enco_core::{Member, NodeId, NodeName, SecretName, SecretScope};
use enco_kernel::{OpenSecrets, SecretValue, SecretVersion, Secrets, StoreError};
use enco_space::Sealed;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::Arc,
};
use tokio::sync::{Mutex, watch};

#[cfg(test)]
mod tests;

/// This node's secrets store.
///
/// It seals a value when the owner sets it, keeps only sealed values in the store, and opens
/// every secret this node resolves into one set, which it publishes again after each write.
/// Writes happen one at a time, each from its check to its publication.
pub struct Vault {
    store: Arc<SqliteStore>,
    identity: Identity,
    published: watch::Sender<Arc<OpenSecrets>>,
    writes: Mutex<()>,
}

/// Why the vault did not open, or refused or failed a write.
#[derive(Debug, thiserror::Error)]
pub enum VaultError {
    /// This node's key file is missing, unreadable or not this node's.
    #[error(transparent)]
    Key(#[from] KeyError),
    /// The name already holds a value kept elsewhere; a name is kept in one place on a node.
    #[error("secret {name} already holds a value {}", kept(*scope))]
    HeldElsewhere {
        /// The secret's name.
        name: SecretName,
        /// Where its value is kept.
        scope: SecretScope,
    },
    /// The name holds no value to remove there.
    #[error("secret {name} holds no value {}", kept(*scope))]
    NoSecret {
        /// The secret's name.
        name: SecretName,
        /// Where the removal looked.
        scope: SecretScope,
    },
    /// The value is larger than a secret may be.
    #[error("a secret's value is at most {limit} bytes")]
    TooLarge {
        /// The largest value, in bytes.
        limit: usize,
    },
    /// The value could not be sealed.
    #[error(transparent)]
    Seal(#[from] SealError),
    /// The store failed, or the control plane took no command.
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// Where a secret in `scope` is kept, as a message says it.
fn kept(scope: SecretScope) -> &'static str {
    match scope {
        SecretScope::Space => "in the Space",
        SecretScope::Local => "on this node alone",
    }
}

impl Vault {
    /// Open the secrets store of `store`'s node, whose private key is kept at `key_file`, and
    /// publish every secret it resolves.
    ///
    /// Fails when the key file is missing, unreadable or of another key pair than the node's
    /// member record names, and when the store cannot be read.
    pub async fn open(store: Arc<SqliteStore>, key_file: &Path) -> Result<Self, VaultError> {
        let identity = keys::identity(key_file, &store.member().sealing_key)?;
        let vault = Self {
            store,
            identity,
            published: watch::Sender::new(Arc::default()),
            writes: Mutex::new(()),
        };
        vault.publish().await?;
        Ok(vault)
    }

    /// Give `name` the value `value`, kept in `scope`, and publish the set it is then part of;
    /// returns the version the value has.
    ///
    /// A Space secret is sealed to every member and decided by the control plane, so it fails
    /// while the control plane is stopped; a local one is sealed to this node and written here.
    /// Refused when the name holds a value in the other scope.
    pub async fn set(
        &self,
        name: SecretName,
        value: SecretValue,
        scope: SecretScope,
    ) -> Result<SecretVersion, VaultError> {
        if value.expose().len() > SECRET_VALUE_MAX_BYTES {
            let limit = SECRET_VALUE_MAX_BYTES;
            return Err(VaultError::TooLarge { limit });
        }
        let _write = self.writes.lock().await;
        let stored = self.store.secrets().await?;
        let elsewhere = match scope {
            SecretScope::Space => SecretScope::Local,
            SecretScope::Local => SecretScope::Space,
        };
        if holds(&stored, &name, elsewhere) {
            let scope = elsewhere;
            return Err(VaultError::HeldElsewhere { name, scope });
        }
        let number = match scope {
            SecretScope::Space => self.set_in_space(name, &value, &stored.members).await?,
            SecretScope::Local => {
                let ciphertext = sealing::seal(&value, [self.store.member()])?;
                self.store.set_local_secret(name, ciphertext).await?
            }
        };
        self.publish().await?;
        Ok(SecretVersion { scope, number })
    }

    /// Seal `value` to `members` and have the control plane record it as `name`'s next value;
    /// the version it got.
    async fn set_in_space(
        &self,
        name: SecretName,
        value: &SecretValue,
        members: &[Member],
    ) -> Result<u64, VaultError> {
        let ciphertext = sealing::seal(value, members)?;
        let to = members.iter().map(|member| member.node).collect();
        let sealed = Sealed { to, ciphertext };
        Ok(self.store.set_secret(name, sealed).await?)
    }

    /// Remove the value of `name` kept in `scope`, and publish the set without it.
    ///
    /// The name keeps counting its versions. Refused when it holds no value there.
    pub async fn remove(&self, name: SecretName, scope: SecretScope) -> Result<(), VaultError> {
        let _write = self.writes.lock().await;
        let removed = match scope {
            SecretScope::Space => self.store.remove_secret(name.clone()).await?,
            SecretScope::Local => self.store.remove_local_secret(name.clone()).await?,
        };
        if !removed {
            return Err(VaultError::NoSecret { name, scope });
        }
        Ok(self.publish().await?)
    }

    /// Open every record this node resolves, and publish them as one set with the row of every
    /// record that holds a value.
    ///
    /// Fails only when the store cannot be read. A record that does not open is left out of the
    /// open secrets, logged, and listed with the reason.
    async fn publish(&self) -> Result<(), StoreError> {
        let stored = self.store.secrets().await?;
        let mut secrets = OpenSecrets::default();
        for resolved in resolve(&stored, self.store.member().node) {
            let Resolved {
                name,
                version,
                members,
                resolves,
            } = resolved;
            let opened = resolves.map(|ciphertext| sealing::open(&self.identity, ciphertext));
            if let Some(Err(reason)) = &opened {
                let scope = version.scope;
                tracing::error!(%name, ?scope, %reason, "secret does not open with this node's key");
            }
            secrets.keep(name.clone(), version, members, opened);
        }
        self.published.send_replace(Arc::new(secrets));
        Ok(())
    }
}

impl Secrets for Vault {
    fn subscribe(&self) -> watch::Receiver<Arc<OpenSecrets>> {
        self.published.subscribe()
    }
}

/// A record that holds a value, as it stands on this node before it is opened.
#[derive(Debug, PartialEq, Eq)]
struct Resolved<'a> {
    name: &'a SecretName,
    version: SecretVersion,
    /// The members that can open it, by name.
    members: BTreeSet<NodeName>,
    /// Its sealed value, when it is what this node resolves the name to; none when this node
    /// does not use it.
    resolves: Option<&'a str>,
}

/// Every record of `stored` that holds a value, as it stands on `node`, in name and scope order.
///
/// This node's own secret wins over the Space's of the same name; a Space secret not sealed to
/// `node` is not used there; a removed secret has no row.
fn resolve(stored: &StoredSecrets, node: NodeId) -> Vec<Resolved<'_>> {
    let names: BTreeMap<_, _> = stored
        .members
        .iter()
        .map(|member| (member.node, &member.name))
        .collect();
    let own = |name: &SecretName| holds(stored, name, SecretScope::Local);
    let mut resolved: Vec<_> = [SecretScope::Space, SecretScope::Local]
        .into_iter()
        .flat_map(|scope| {
            stored
                .records(scope)
                .iter()
                .map(move |record| (scope, record))
        })
        .filter_map(|(scope, record)| {
            let sealed = record.sealed.as_ref()?;
            let used =
                sealed.to.contains(&node) && (scope == SecretScope::Local || !own(&record.name));
            Some(Resolved {
                name: &record.name,
                version: SecretVersion {
                    scope,
                    number: record.version,
                },
                members: sealed
                    .to
                    .iter()
                    .filter_map(|node| names.get(node).map(|name| (*name).clone()))
                    .collect(),
                resolves: used.then_some(sealed.ciphertext.as_str()),
            })
        })
        .collect();
    resolved.sort_by(|a, b| (a.name, a.version.scope).cmp(&(b.name, b.version.scope)));
    resolved
}

/// Whether `name` holds a value kept in `scope`.
fn holds(stored: &StoredSecrets, name: &SecretName, scope: SecretScope) -> bool {
    stored
        .records(scope)
        .iter()
        .any(|record| record.name == *name && record.sealed.is_some())
}
