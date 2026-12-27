//! The vault: the one owner that writes secrets, opens them and publishes the open set.
use super::{
    SealError, keys,
    sealing::{self, Recipients},
};
use crate::{
    following::Following,
    key_file::KeyError,
    limits::SECRET_VALUE_MAX_BYTES,
    store::{FullNodeStore, MemberChange, Outdated, SecretRecipient, StoredSecrets},
};
use age::pq::Identity;
use enco_core::{NodeId, NodeName, Scope, SecretName};
use enco_kernel::{
    ControlError, OpenSecrets, SecretValue, SecretVersion, Secrets, Store, StoreError, SubmitError,
};
use enco_space::Resealed;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::Arc,
};
use tokio::sync::{Mutex, MutexGuard, watch};

#[cfg(test)]
mod tests;

/// This node's secrets store.
///
/// It seals a value when the owner sets it, keeps only sealed values in the store, and opens
/// every secret this node resolves into one set. It publishes the set again whenever the records
/// it was opened from have changed: after each of its own writes, and, while it follows the
/// store, after what other members wrote is applied here. Writes happen one at a time, each
/// from its check to its publication. A change of the Space's members takes a turn as well: it may
/// seal every value anew.
pub struct Vault {
    store: Arc<FullNodeStore>,
    identity: Identity,
    published: watch::Sender<Arc<OpenSecrets>>,
    /// Held from a write's check to its publication. It holds the records the published set was
    /// opened from; none before the first publication.
    opened_from: Mutex<Option<StoredSecrets>>,
}

/// The vault's turn to write, with the records the published set was opened from.
type Turn<'a> = MutexGuard<'a, Option<StoredSecrets>>;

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
        scope: Scope,
    },
    /// The name holds no value to remove there.
    #[error("secret {name} holds no value {}", kept(*scope))]
    NoSecret {
        /// The secret's name.
        name: SecretName,
        /// Where the removal looked.
        scope: Scope,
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
    /// This node has no decision of the control plane on the secret command.
    #[error(transparent)]
    Control(#[from] ControlError),
    /// This node's store failed.
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl From<SubmitError> for VaultError {
    fn from(error: SubmitError) -> Self {
        match error {
            SubmitError::Control(error) => Self::Control(error),
            SubmitError::Store(error) => Self::Store(error),
        }
    }
}

/// Why the Space's members were not changed: the change could not be prepared, or it was not
/// decided.
#[derive(Debug, thiserror::Error)]
pub enum MemberChangeError {
    /// A Space secret does not open on this node, so its value cannot be sealed anew.
    #[error("secret {name} does not open on this node, so it cannot be sealed anew: {reason}")]
    Unopenable {
        /// The secret's name.
        name: SecretName,
        /// Why it did not open.
        reason: String,
    },
    /// The value could not be sealed.
    #[error(transparent)]
    Seal(#[from] SealError),
    /// This node has no decision on the change, or its store failed.
    #[error(transparent)]
    Submit(#[from] SubmitError),
}

impl From<StoreError> for MemberChangeError {
    fn from(error: StoreError) -> Self {
        Self::Submit(error.into())
    }
}

/// Where a secret in `scope` is kept, as a message says it.
fn kept(scope: Scope) -> &'static str {
    match scope {
        Scope::Space => "in the Space",
        Scope::Node => "on this node alone",
    }
}

impl Vault {
    /// Open the secrets store of `store`'s node, whose private key is kept at `key_file`, and
    /// publish every secret it resolves.
    ///
    /// Fails when the key file is missing, unreadable or of another key pair than the node's
    /// member record names, and when the store cannot be read.
    pub async fn open(store: Arc<FullNodeStore>, key_file: &Path) -> Result<Self, VaultError> {
        let identity = keys::identity(key_file, &store.as_recipient().sealing_key)?;
        let vault = Self {
            store,
            identity,
            published: watch::Sender::new(Arc::default()),
            opened_from: Mutex::new(None),
        };
        vault.publish(&mut vault.opened_from.lock().await).await?;
        Ok(vault)
    }

    /// Publish again after every change the store applies to the control plane, until shutdown.
    ///
    /// What another member set or removed, and a secret sealed anew as another member had the
    /// members change, reach the set this way. A change that leaves this node's records as they
    /// were publishes nothing.
    pub fn follow(self: Arc<Self>) -> Following {
        let mut applied = self.store.applied();
        Following::start(|stop| async move {
            loop {
                // The first turn takes up what was applied since the vault opened.
                applied.borrow_and_update();
                let published = async {
                    let mut turn = self.opened_from.lock().await;
                    self.publish(&mut turn).await
                };
                if let Err(error) = published.await {
                    tracing::error!(%error, "secrets not opened again; the next change the store applies retries");
                }
                tokio::select! {
                    () = stop.cancelled() => return,
                    changed = applied.changed() => if changed.is_err() { return },
                }
            }
        })
    }

    /// Give `name` the value `value`, kept in `scope`, and publish the set it is then part of;
    /// returns the version the value has.
    ///
    /// A Space secret is sealed to every full node and decided by the control plane, so it fails
    /// while the control plane takes no command from this node; one of the node's own is sealed
    /// to this node and written here. A Space secret is sealed again when the full nodes changed
    /// before the control plane decided it. Refused when the name holds a value in the other
    /// scope.
    pub async fn set(
        &self,
        name: SecretName,
        value: SecretValue,
        scope: Scope,
    ) -> Result<SecretVersion, VaultError> {
        if value.expose().len() > SECRET_VALUE_MAX_BYTES {
            let limit = SECRET_VALUE_MAX_BYTES;
            return Err(VaultError::TooLarge { limit });
        }
        let mut turn = self.opened_from.lock().await;
        let stored = self.store.secrets().await?;
        let elsewhere = match scope {
            Scope::Space => Scope::Node,
            Scope::Node => Scope::Space,
        };
        // Only the vault writes the node's own secrets, so none changes during its turn, and the
        // check reads the records once.
        if holds(&stored, &name, elsewhere) {
            let scope = elsewhere;
            return Err(VaultError::HeldElsewhere { name, scope });
        }
        let number = match scope {
            Scope::Space => {
                let mut stored = stored;
                loop {
                    let sealed = Recipients::of(&stored.recipients)?.seal(&value)?;
                    match self.store.set_secret(name.clone(), sealed).await? {
                        Ok(number) => break number,
                        Err(Outdated) => stored = self.changed_since(&stored).await?,
                    }
                }
            }
            Scope::Node => {
                let ciphertext = Recipients::of([self.store.as_recipient()])?
                    .seal(&value)?
                    .ciphertext;
                self.store.set_node_secret(name, ciphertext).await?
            }
        };
        self.publish(&mut turn).await?;
        Ok(SecretVersion { scope, number })
    }

    /// Remove the value of `name` kept in `scope`, and publish the set without it.
    ///
    /// The name keeps counting its versions. Refused when it holds no value there.
    pub async fn remove(&self, name: SecretName, scope: Scope) -> Result<(), VaultError> {
        let mut turn = self.opened_from.lock().await;
        let removed = match scope {
            Scope::Space => self.store.remove_secret(name.clone()).await?,
            Scope::Node => self.store.remove_node_secret(name.clone()).await?,
        };
        if !removed {
            return Err(VaultError::NoSecret { name, scope });
        }
        Ok(self.publish(&mut turn).await?)
    }

    /// Have `submit` change the Space's members; whether the change was made, or why the control
    /// plane refused it.
    ///
    /// Every Space secret is sealed anew for a change of who the full nodes are.
    /// The secrets are sealed to the full nodes the change leaves, which `after` gives of those
    /// now. A change that leaves them as they are is submitted with none. It takes the vault's turn
    /// like a set, and is prepared again while the control plane answers that the full nodes or the
    /// secrets changed first. Every sealing key a change brings is read even when no secret holds a
    /// value. The open set is published as the change leaves the records before this returns.
    pub(crate) async fn change_members<R, S>(
        &self,
        after: impl Fn(&[SecretRecipient]) -> Vec<SecretRecipient>,
        submit: impl Fn(BTreeMap<SecretName, Resealed>) -> S,
    ) -> Result<Result<(), R>, MemberChangeError>
    where
        S: Future<Output = Result<MemberChange<R>, SubmitError>>,
    {
        let mut turn = self.opened_from.lock().await;
        let mut stored = self.store.secrets().await?;
        let changed = loop {
            let recipients = after(&stored.recipients);
            let secrets = if recipients == stored.recipients {
                BTreeMap::new()
            } else {
                self.reseal(&stored, &recipients)?
            };
            match submit(secrets).await? {
                MemberChange::Made => break Ok(()),
                MemberChange::Refused(refused) => break Err(refused),
                MemberChange::Outdated(Outdated) => stored = self.changed_since(&stored).await?,
            }
        };
        self.publish(&mut turn).await?;
        Ok(changed)
    }

    /// Every Space secret of `stored` that holds a value, opened with this node's key and sealed
    /// anew to `recipients`, by name.
    ///
    /// A secret that does not open on this node fails rather than drop the secret for everyone.
    fn reseal(
        &self,
        stored: &StoredSecrets,
        recipients: &[SecretRecipient],
    ) -> Result<BTreeMap<SecretName, Resealed>, MemberChangeError> {
        let recipients = Recipients::of(recipients)?;
        let mut secrets = BTreeMap::new();
        for record in &stored.space {
            let Some(sealed) = &record.sealed else {
                continue;
            };
            let name = record.name.clone();
            let value = sealing::open(&self.identity, &sealed.ciphertext).map_err(|reason| {
                let name = name.clone();
                MemberChangeError::Unopenable { name, reason }
            })?;
            let resealed = Resealed {
                version: record.version,
                sealed: recipients.seal(&value)?,
            };
            secrets.insert(name, resealed);
        }
        Ok(secrets)
    }

    /// Read the records again after the control plane answered a command prepared from
    /// `prepared_from` outdated.
    ///
    /// Every redo must be explained by a change, so records that are those the rejected
    /// command was prepared from are a fault of the store, not a reason to prepare yet again.
    async fn changed_since(
        &self,
        prepared_from: &StoredSecrets,
    ) -> Result<StoredSecrets, StoreError> {
        let stored = self.store.secrets().await?;
        if stored == *prepared_from {
            return Err(StoreError::backend(
                "the control plane answered outdated, and the records have not changed",
            ));
        }
        Ok(stored)
    }

    /// Open every record this node resolves, and publish them as one set with the row of every
    /// record that holds a value.
    ///
    /// Nothing is published when the records are those the published set was opened from. Fails
    /// only when the store cannot be read. A record that does not open is left out of the
    /// open secrets, logged, and listed with the reason.
    async fn publish(&self, turn: &mut Turn<'_>) -> Result<(), StoreError> {
        let stored = self.store.secrets().await?;
        if turn.as_ref() == Some(&stored) {
            return Ok(());
        }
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
        **turn = Some(stored);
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
    /// The full nodes that can open it, by name.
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
        .recipients
        .iter()
        .map(|full| (full.node, &full.name))
        .collect();
    let own = |name: &SecretName| holds(stored, name, Scope::Node);
    let mut resolved: Vec<_> = [Scope::Space, Scope::Node]
        .into_iter()
        .flat_map(|scope| {
            stored
                .records(scope)
                .iter()
                .map(move |record| (scope, record))
        })
        .filter_map(|(scope, record)| {
            let sealed = record.sealed.as_ref()?;
            let used = sealed.to.contains(&node) && (scope == Scope::Node || !own(&record.name));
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
fn holds(stored: &StoredSecrets, name: &SecretName, scope: Scope) -> bool {
    stored
        .records(scope)
        .iter()
        .any(|record| record.name == *name && record.sealed.is_some())
}
