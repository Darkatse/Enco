//! What the secrets store keeps in the store: the Space's secrets, which the control plane
//! decides, and this node's own, which it writes beside them.
//!
//! Only sealed values pass through here; sealing and opening belong to the secrets store. A
//! node's joining passes through here as well, since it carries every value sealed anew.
use super::{SqliteStore, backend, control};
use crate::sqlite::{text, unsigned};
use enco_core::{CommandId, Member, NodeId, NodeName, SecretName, SecretScope};
use enco_kernel::StoreError;
use enco_space::{Command, CommandBody, Decision, Rejection, Resealed, Sealed, SecretRecord};
use rusqlite::{Connection, params};
use std::collections::{BTreeMap, BTreeSet};

#[cfg(test)]
mod tests;

/// The secrets as the store holds them, read at one moment.
#[derive(Debug, PartialEq)]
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

/// Why the control plane did not let a node join the Space.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, thiserror::Error)]
#[serde(rename_all = "snake_case")]
pub enum JoinRefused {
    /// Another member has the name the node asked for.
    #[error("a member of the Space is already named {name}")]
    NameTaken {
        /// The name both would have.
        name: NodeName,
    },
    /// The node is a member already, under another record than the one it gave.
    #[error("node {node} is already a member of the Space, under another record")]
    MemberDiffers {
        /// The member that gave another record.
        node: NodeId,
    },
}

/// The command was prepared from members or secrets that changed before it was decided, which
/// recorded nothing.
///
/// The caller reads again and prepares again under a new identity: what it prepared from no
/// longer holds.
#[derive(Debug)]
pub(crate) struct Outdated;

impl SqliteStore {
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

    /// Have the control plane give the Space's secret `name` the value `sealed`.
    ///
    /// Returns the version the value has, or [`Outdated`] when the members changed before it
    /// was decided.
    ///
    /// `sealed` must be sealed to the members as this store holds them. Since any member hands
    /// commands to the control plane, a node may join between that read and this command: a
    /// value the control plane finds sealed to others is `Outdated`, and recorded nothing.
    pub(crate) async fn set_secret(
        &self,
        name: SecretName,
        sealed: Sealed,
    ) -> Result<Result<u64, Outdated>, StoreError> {
        let body = CommandBody::SetSecret { name, sealed };
        let (command, decision) = self.decide(body).await?;
        match decision {
            Decision::SecretSet { version } => Ok(Ok(version)),
            Decision::Rejected {
                reason: Rejection::SealedToOthers,
            } => Ok(Err(Outdated)),
            decision => Err(control::unexpected(command, &decision)),
        }
    }

    /// Have `member` join the Space, with `secrets` as the Space's secrets sealed anew.
    ///
    /// The outer failure is the store's; within it, [`Outdated`] says what they were prepared
    /// from changed before the control plane decided; innermost is whether the node joined or
    /// why the control plane refused it.
    ///
    /// `secrets` must hold every secret that holds a value as this store holds them, sealed to
    /// the members and `member`. Since any member hands commands to the control plane, a secret
    /// may be set or removed, or the members change, between that read and this command: the
    /// answer is `Outdated` then, and nothing was recorded.
    pub(crate) async fn join(
        &self,
        member: Member,
        secrets: BTreeMap<SecretName, Resealed>,
    ) -> Result<Result<Result<(), JoinRefused>, Outdated>, StoreError> {
        let (name, node) = (member.name.clone(), member.node);
        let body = CommandBody::Join { member, secrets };
        let (command, decision) = self.decide(body).await?;
        match decision {
            Decision::Joined | Decision::AlreadyJoined => Ok(Ok(Ok(()))),
            Decision::Rejected {
                reason: Rejection::NameTaken,
            } => Ok(Ok(Err(JoinRefused::NameTaken { name }))),
            Decision::Rejected {
                reason: Rejection::MemberDiffers,
            } => Ok(Ok(Err(JoinRefused::MemberDiffers { node }))),
            Decision::Rejected {
                reason: Rejection::SecretsChanged | Rejection::SealedToOthers,
            } => Ok(Err(Outdated)),
            decision => Err(control::unexpected(command, &decision)),
        }
    }

    /// Have the control plane remove the value of the Space's secret `name`; whether it held
    /// one to remove.
    pub(crate) async fn remove_secret(&self, name: SecretName) -> Result<bool, StoreError> {
        let body = CommandBody::RemoveSecret { name };
        let (command, decision) = self.decide(body).await?;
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
    async fn decide(&self, body: CommandBody) -> Result<(CommandId, Decision), StoreError> {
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
