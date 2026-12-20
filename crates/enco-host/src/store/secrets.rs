//! What the secrets store keeps in the store: the Space's secrets, which the control plane
//! decides, and this node's own, which it writes beside them.
//!
//! Only sealed values pass through here; sealing and opening belong to the secrets store. A
//! node's joining passes through here as well, since it carries every value sealed anew.
use super::{BackendResult, SqliteStore, control};
use crate::sqlite::{text, unsigned};
use enco_core::{CommandId, Member, NodeId, NodeName, SecretName, SecretScope};
use enco_kernel::{StoreError, SubmitError};
use enco_space::{
    Command, CommandBody, JoinRejection, Joined, RemoveSecretRejection, Resealed, Sealed,
    SecretRecord, SetSecretRejection,
};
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

/// What one attempt to join a node through the control plane resolved to.
#[derive(Debug)]
pub(crate) enum JoinAttempt {
    /// The node is a member under the record it gave.
    Joined,
    /// It was [`Outdated`]: what it was prepared from changed before it was decided.
    Outdated(Outdated),
    /// The control plane refused the join, for this reason.
    Refused(JoinRefused),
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
    /// value whose recipients do not match the members is `Outdated`, and recorded nothing.
    pub(crate) async fn set_secret(
        &self,
        name: SecretName,
        sealed: Sealed,
    ) -> Result<Result<u64, Outdated>, SubmitError> {
        let body = CommandBody::SetSecret { name, sealed };
        match self.decide(body, control::set_secret_decision).await? {
            Ok(version) => Ok(Ok(version)),
            Err(SetSecretRejection::RecipientsMismatch) => Ok(Err(Outdated)),
        }
    }

    /// Have `member` join the Space, with `secrets` as the Space's secrets sealed anew.
    ///
    /// `secrets` must hold every secret that holds a value as this store holds them, sealed to
    /// the members and `member`. Since any member hands commands to the control plane, a secret
    /// may be set or removed, or the members change, between that read and this command: the
    /// answer is [`Outdated`] then, and nothing was recorded.
    pub(crate) async fn join(
        &self,
        member: Member,
        secrets: BTreeMap<SecretName, Resealed>,
    ) -> Result<JoinAttempt, SubmitError> {
        let (name, node) = (member.name.clone(), member.node);
        let body = CommandBody::Join { member, secrets };
        Ok(match self.decide(body, control::join_decision).await? {
            Ok(Joined::Now | Joined::Already) => JoinAttempt::Joined,
            Err(JoinRejection::NameTaken) => JoinAttempt::Refused(JoinRefused::NameTaken { name }),
            Err(JoinRejection::MemberDiffers) => {
                JoinAttempt::Refused(JoinRefused::MemberDiffers { node })
            }
            Err(JoinRejection::SecretsChanged | JoinRejection::RecipientsMismatch) => {
                JoinAttempt::Outdated(Outdated)
            }
        })
    }

    /// Have the control plane remove the value of the Space's secret `name`; whether it held
    /// one to remove.
    pub(crate) async fn remove_secret(&self, name: SecretName) -> Result<bool, SubmitError> {
        let body = CommandBody::RemoveSecret { name };
        match self.decide(body, control::remove_secret_decision).await? {
            Ok(()) => Ok(true),
            Err(RemoveSecretRejection::NoSecret) => Ok(false),
        }
    }

    /// Have the control plane decide `body` under a new identity; how it was decided, as
    /// `decision` reads a command of its kind.
    async fn decide<T: Send + 'static>(
        &self,
        body: CommandBody,
        decision: fn(&Connection, CommandId) -> Result<T, StoreError>,
    ) -> Result<T, SubmitError> {
        let id = CommandId::new();
        self.consensus.submit(Command { id, body }).await?;
        Ok(self
            .read(move |connection| decision(connection, id))
            .await?)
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
                .backend()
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
                .backend()?;
            Ok(removed > 0)
        })
        .await
    }
}

/// This node's own secrets, each read as sealed to `node` alone, in name order.
fn local(connection: &Connection, node: NodeId) -> Result<Vec<SecretRecord>, StoreError> {
    connection
        .prepare("SELECT name, version, ciphertext FROM local_secrets ORDER BY name")
        .backend()?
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
        .backend()?
        .collect::<Result<_, _>>()
        .backend()
}
