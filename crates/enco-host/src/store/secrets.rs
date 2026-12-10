//! What the secrets store keeps in the store: the Space's secrets, which the control plane
//! decides, and this node's own, which it writes beside them.
//!
//! Only sealed values pass through here; sealing and opening belong to the secrets store.
use super::{SqliteStore, backend, control};
use crate::sqlite::{text, unsigned};
use enco_core::{CommandId, Member, NodeId, SecretName, SecretScope};
use enco_kernel::StoreError;
use enco_space::{Command, CommandBody, Decision, Rejection, Sealed, SecretRecord};
use rusqlite::{Connection, params};
use std::collections::BTreeSet;

#[cfg(test)]
mod tests;

/// The secrets as the store holds them, read at one moment.
#[derive(Debug)]
pub(crate) struct StoredSecrets {
    /// The Space's members, with the keys its secrets are sealed with, in node-identity order.
    pub(crate) members: Vec<Member>,
    /// The Space's secrets, in name order.
    pub(crate) space: Vec<SecretRecord>,
    /// This node's own secrets, each sealed to this node alone, in name order.
    pub(crate) local: Vec<SecretRecord>,
}

impl StoredSecrets {
    /// The records kept in `scope`, in name order.
    pub(crate) fn records(&self, scope: SecretScope) -> &[SecretRecord] {
        match scope {
            SecretScope::Space => &self.space,
            SecretScope::Local => &self.local,
        }
    }
}

impl SqliteStore {
    /// This node's member record, as it was when the store opened.
    pub(crate) fn member(&self) -> &Member {
        &self.member
    }

    /// The members and every secret, in one read.
    pub(crate) async fn secrets(&self) -> Result<StoredSecrets, StoreError> {
        let node = self.member.node;
        self.read(move |connection| {
            Ok(StoredSecrets {
                members: control::members(connection)?,
                space: control::secrets::read(connection)?,
                local: local(connection, node)?,
            })
        })
        .await
    }

    /// Have the control plane give the Space's secret `name` the value `sealed`; the version the
    /// value has.
    ///
    /// `sealed` must be sealed to the members as this store holds them: no command changes them,
    /// so a value the control plane finds sealed to others is a fault of the caller.
    pub(crate) async fn set_secret(
        &self,
        name: SecretName,
        sealed: Sealed,
    ) -> Result<u64, StoreError> {
        let body = CommandBody::SetSecret { name, sealed };
        let (command, decision) = self.decide_secret(body).await?;
        match decision {
            Decision::SecretSet { version } => Ok(version),
            decision => Err(control::unexpected(command, &decision)),
        }
    }

    /// Have the control plane remove the value of the Space's secret `name`; whether it held
    /// one to remove.
    pub(crate) async fn remove_secret(&self, name: SecretName) -> Result<bool, StoreError> {
        let body = CommandBody::RemoveSecret { name };
        let (command, decision) = self.decide_secret(body).await?;
        match decision {
            Decision::SecretRemoved => Ok(true),
            Decision::Rejected {
                reason: Rejection::NoSecret,
            } => Ok(false),
            decision => Err(control::unexpected(command, &decision)),
        }
    }

    /// Give this node's own secret `name` the value `ciphertext`, sealed to this node alone; the
    /// version the value has.
    pub(crate) async fn set_local_secret(
        &self,
        name: SecretName,
        ciphertext: String,
    ) -> Result<u64, StoreError> {
        self.run(move |connection| {
            connection
                .query_row(
                    "INSERT INTO local_secrets(name, version, ciphertext) VALUES (?, 1, ?)
                     ON CONFLICT(name) DO UPDATE SET version = version + 1, ciphertext = excluded.ciphertext
                     RETURNING version",
                    params![name.as_str(), ciphertext],
                    |row| unsigned(row, 0),
                )
                .map_err(backend)
        })
        .await
    }

    /// Remove the value of this node's own secret `name`; whether it held one to remove.
    ///
    /// The name keeps its row, without a value, so its version goes on counting.
    pub(crate) async fn remove_local_secret(&self, name: SecretName) -> Result<bool, StoreError> {
        self.run(move |connection| {
            let removed = connection
                .execute(
                    "UPDATE local_secrets SET version = version + 1, ciphertext = NULL
                     WHERE name = ? AND ciphertext IS NOT NULL",
                    [name.as_str()],
                )
                .map_err(backend)?;
            Ok(removed > 0)
        })
        .await
    }

    /// Submit `body` under a new identity; the identity and how it was decided.
    async fn decide_secret(&self, body: CommandBody) -> Result<(CommandId, Decision), StoreError> {
        let id = CommandId::new();
        self.consensus.submit(Command { id, body }).await?;
        let decision = self
            .read(move |connection| control::decision(connection, id))
            .await?;
        Ok((id, decision))
    }
}

/// This node's own secrets, each read as sealed to `node` alone, in name order.
fn local(connection: &Connection, node: NodeId) -> Result<Vec<SecretRecord>, StoreError> {
    connection
        .prepare("SELECT name, version, ciphertext FROM local_secrets ORDER BY name")
        .map_err(backend)?
        .query_map([], |row| {
            let ciphertext: Option<String> = row.get(2)?;
            Ok(SecretRecord {
                name: text(row, 0)?,
                version: unsigned(row, 1)?,
                sealed: ciphertext.map(|ciphertext| Sealed {
                    to: BTreeSet::from([node]),
                    ciphertext,
                }),
            })
        })
        .map_err(backend)?
        .collect::<Result<_, _>>()
        .map_err(backend)
}
