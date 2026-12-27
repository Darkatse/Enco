//! What the secrets store keeps in the store: the Space's secrets, which the control plane
//! decides, and this node's own, which it writes beside them.
//!
//! Only sealed values pass through here; sealing and opening belong to the secrets store.
use super::{BackendResult, FullNodeStore, control, signed};
use crate::sqlite::{text, unsigned};
use enco_core::{
    FullMember, Member, NodeId, NodeName, Scope, Sealed, SealingKey, SecretName, SecretRecord,
};
use enco_kernel::{StoreError, SubmitError};
use enco_space::{CommandBody, RemoveSecretRejection, SetSecretRejection};
use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior, params};
use std::collections::BTreeSet;

#[cfg(test)]
mod tests;

/// The secrets as the store holds them, read at one moment.
#[derive(Debug, PartialEq)]
pub(crate) struct StoredSecrets {
    /// The Space's full nodes, which its secrets are sealed to, in node-identity order.
    pub(crate) recipients: Vec<SecretRecipient>,
    /// The Space's secrets, in name order.
    pub(crate) space: Vec<SecretRecord>,
    /// This node's own secrets, each sealed to this node alone, in name order.
    pub(crate) node: Vec<SecretRecord>,
}

/// A full node, as secrets are sealed to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SecretRecipient {
    pub(crate) node: NodeId,
    pub(crate) name: NodeName,
    pub(crate) sealing_key: SealingKey,
}

impl From<FullMember<'_>> for SecretRecipient {
    fn from(full: FullMember<'_>) -> Self {
        Self {
            node: full.node,
            name: full.name.clone(),
            sealing_key: full.sealing_key.clone(),
        }
    }
}

impl StoredSecrets {
    /// The records of `scope`, in name order.
    pub(crate) fn records(&self, scope: Scope) -> &[SecretRecord] {
        match scope {
            Scope::Space => &self.space,
            Scope::Node => &self.node,
        }
    }
}

/// The command was prepared from members or secrets that changed before it was decided, which
/// recorded nothing.
///
/// The caller reads again and prepares again under a new identity: what it prepared from no
/// longer holds.
#[derive(Debug)]
pub(crate) struct Outdated;

impl FullNodeStore {
    /// This node, as secrets are sealed to it.
    pub(crate) fn as_recipient(&self) -> &SecretRecipient {
        &self.as_recipient
    }

    /// The full nodes and every secret, in one read.
    pub(crate) async fn secrets(&self) -> Result<StoredSecrets, StoreError> {
        let node = self.space.member.node;
        self.database
            .read(move |connection| {
                let members = control::members::current(connection)?;
                let full = members.iter().filter_map(Member::as_full);
                Ok(StoredSecrets {
                    recipients: full.map(Into::into).collect(),
                    space: control::secrets::read(connection)?,
                    node: node_secrets(connection, node)?,
                })
            })
            .await
    }

    /// Have the control plane give the Space's secret `name` the value `sealed`.
    ///
    /// Returns the version the value has, or [`Outdated`] when the full nodes changed before it
    /// was decided.
    ///
    /// `sealed` must be sealed to the full nodes as this store holds them. Since any member hands
    /// commands to the control plane, they may change between that read and this command: a value
    /// whose recipients do not match them is `Outdated`, and recorded nothing.
    pub(crate) async fn set_secret(
        &self,
        name: SecretName,
        sealed: Sealed,
    ) -> Result<Result<u64, Outdated>, SubmitError> {
        let body = CommandBody::SetSecret { name, sealed };
        match self
            .space
            .decide(body, control::set_secret_decision)
            .await?
        {
            Ok(version) => Ok(Ok(version)),
            Err(SetSecretRejection::RecipientsMismatch) => Ok(Err(Outdated)),
        }
    }

    /// Have the control plane remove the value of the Space's secret `name`; whether it held
    /// one to remove.
    pub(crate) async fn remove_secret(&self, name: SecretName) -> Result<bool, SubmitError> {
        let body = CommandBody::RemoveSecret { name };
        match self
            .space
            .decide(body, control::remove_secret_decision)
            .await?
        {
            Ok(()) => Ok(true),
            Err(RemoveSecretRejection::NoSecret) => Ok(false),
        }
    }

    /// Give this node's own secret `name` the value `ciphertext`, sealed to this node alone; the
    /// version the value has.
    pub(crate) async fn set_node_secret(
        &self,
        name: SecretName,
        ciphertext: String,
    ) -> Result<u64, StoreError> {
        let node = self.space.member.node;
        self.database
            .write(move |database| {
                let tx = database
                    .connection
                    .transaction_with_behavior(TransactionBehavior::Immediate)
                    .backend()?;
                let earlier = node_secret(&tx, node, &name)?;
                let given =
                    SecretRecord::given(name, sealed_to(node, ciphertext), earlier.as_ref());
                write_node_secret(&tx, &given)?;
                tx.commit().backend()?;
                Ok(given.version)
            })
            .await
    }

    /// Remove the value of this node's own secret `name`; whether it held one to remove.
    ///
    /// The name keeps its row, without a value, so its version goes on counting.
    pub(crate) async fn remove_node_secret(&self, name: SecretName) -> Result<bool, StoreError> {
        let node = self.space.member.node;
        self.database
            .write(move |database| {
                let tx = database
                    .connection
                    .transaction_with_behavior(TransactionBehavior::Immediate)
                    .backend()?;
                let held = node_secret(&tx, node, &name)?;
                let Some(removed) = held.as_ref().and_then(SecretRecord::removed) else {
                    return Ok(false);
                };
                write_node_secret(&tx, &removed)?;
                tx.commit().backend()?;
                Ok(true)
            })
            .await
    }
}

/// A value of `node`'s own: no other node can open it.
fn sealed_to(node: NodeId, ciphertext: String) -> Sealed {
    Sealed {
        to: BTreeSet::from([node]),
        ciphertext,
    }
}

/// The own secrets of this node, `node`, in name order.
fn node_secrets(connection: &Connection, node: NodeId) -> Result<Vec<SecretRecord>, StoreError> {
    connection
        .prepare("SELECT name, version, ciphertext FROM node_secrets ORDER BY name")
        .backend()?
        .query_map([], |row| secret_in(row, node))
        .backend()?
        .collect::<Result<_, _>>()
        .backend()
}

/// The record of the secret `name` of this node, `node`; none when it was never set.
fn node_secret(
    connection: &Connection,
    node: NodeId,
    name: &SecretName,
) -> Result<Option<SecretRecord>, StoreError> {
    connection
        .query_row(
            "SELECT name, version, ciphertext FROM node_secrets WHERE name = ?",
            [name.as_str()],
            |row| secret_in(row, node),
        )
        .optional()
        .backend()
}

/// The own secret of `node` in `row`, which holds its name, version and ciphertext.
fn secret_in(row: &Row<'_>, node: NodeId) -> rusqlite::Result<SecretRecord> {
    let ciphertext: Option<String> = row.get(2)?;
    Ok(SecretRecord {
        name: text(row, 0)?,
        version: unsigned(row, 1)?,
        sealed: ciphertext.map(|ciphertext| sealed_to(node, ciphertext)),
    })
}

/// Replace the record of one of this node's own secrets with `secret`.
fn write_node_secret(connection: &Connection, secret: &SecretRecord) -> Result<(), StoreError> {
    let ciphertext = secret.sealed.as_ref().map(|sealed| &sealed.ciphertext);
    connection
        .execute(
            "INSERT OR REPLACE INTO node_secrets(name, version, ciphertext) VALUES (?, ?, ?)",
            params![secret.name.as_str(), signed(secret.version)?, ciphertext],
        )
        .backend()?;
    Ok(())
}
