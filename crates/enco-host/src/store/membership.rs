//! What `Membership` keeps and submits in the store: the tickets this node issued, and the
//! commands that change the Space's members and this node's record.
//!
//! What a node brings to become a member is here too.
//!
//! Only the hash of a ticket's secret is kept: a node that presents one proves it with the
//! secret itself, which never passes through the store.
use super::{BackendResult, Outdated, SqliteStore, control};
use crate::sqlite::{optional_text, text, timestamp};
use chrono::{DateTime, Utc};
use enco_core::{
    Addresses, ContentHash, EndpointId, IdentityKey, Member, NodeId, NodeName, Relay, RelayUrl,
    SealingKey, SecretName,
};
use enco_kernel::{StoreError, SubmitError};
use enco_space::{
    CommandBody, JoinRejection, Joined, RemoveMemberRejection, Resealed, SetReachabilityRejection,
};
use rusqlite::{OptionalExtension, params};
use std::collections::BTreeMap;

/// What a node brings to a Space besides its identity, whether it founds the Space or joins
/// it.
#[derive(Debug, Clone)]
pub struct Entrant {
    /// The node's name in the Space.
    pub name: NodeName,
    /// The public half of the key pair the node receives secrets with.
    pub sealing_key: SealingKey,
    /// The public half of the key pair the node proves itself with to other members.
    pub identity_key: IdentityKey,
    /// What other members address the node's end of a connection by.
    pub endpoint: EndpointId,
    /// Where other members can dial the node.
    pub addresses: Addresses,
}

impl Entrant {
    /// The record of `node` that brings this; it runs no relay until it declares one.
    pub fn member(self, node: NodeId) -> Member {
        let Self {
            name,
            sealing_key,
            identity_key,
            endpoint,
            addresses,
        } = self;
        Member {
            node,
            name,
            sealing_key,
            identity_key,
            endpoint,
            addresses,
            relay: None,
        }
    }
}

/// Why a ticket could not be used.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, thiserror::Error,
)]
#[serde(rename_all = "snake_case")]
pub enum TicketRefused {
    /// No ticket was issued with this secret.
    #[error("this member issued no such ticket")]
    Unknown,
    /// The ticket's lifetime had passed when it was first used.
    #[error("the ticket has expired")]
    Expired,
    /// Another node has used the ticket.
    #[error("another node has used the ticket")]
    UsedByAnother,
}

/// Why the control plane did not let a node join the Space.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, thiserror::Error)]
#[serde(rename_all = "snake_case")]
pub enum JoinRefused {
    /// The node was a member and was removed from the Space, which nothing takes back.
    #[error(
        "node {node} was removed from the Space, and a removed node does not join again; join with a new home instead"
    )]
    Removed {
        /// The node that asked to join.
        node: NodeId,
    },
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
    /// Another member already runs a relay at the URL the node's record declares.
    #[error(
        "another member of the Space already runs a relay at the URL this node's record declares"
    )]
    RelayTaken,
}

/// The control plane did not let this node run a relay at `url`: another member runs one there.
#[derive(Debug, thiserror::Error)]
#[error("another member of the Space already runs a relay at {url}")]
pub struct RelayTaken {
    /// Where this node would have run its relay.
    pub url: RelayUrl,
}

/// The control plane did not remove the member: it votes on the order of commands.
#[derive(Debug, thiserror::Error)]
#[error("it votes on the Space's control plane, and a member that votes cannot be removed")]
pub struct StillVotes;

/// What one attempt to change the Space's members through the control plane came to.
#[derive(Debug)]
pub(crate) enum MemberChange<R> {
    /// The members are as the attempt asked for.
    Made,
    /// It was [`Outdated`]: what it was prepared from changed before it was decided.
    Outdated(Outdated),
    /// The control plane refused the change, for this reason.
    Refused(R),
}

impl SqliteStore {
    /// Record a ticket this node issues: the hash of its secret, valid until `expires_at`.
    pub(crate) async fn issue_ticket(
        &self,
        secret_hash: ContentHash,
        expires_at: DateTime<Utc>,
    ) -> Result<(), StoreError> {
        self.database
            .write(move |database| {
                database
                    .connection
                    .execute(
                        "INSERT INTO tickets(secret_hash, expires_at) VALUES (?, ?)",
                        params![secret_hash.to_string(), timestamp(expires_at)],
                    )
                    .backend()?;
                Ok(())
            })
            .await
    }

    /// Use the ticket whose secret hashes to `secret_hash` for `node` at `now`; whether it was
    /// used, or why not.
    ///
    /// One node uses a ticket: that node may use it again at any time, since the lifetime
    /// bounds only the first use.
    pub(crate) async fn use_ticket(
        &self,
        secret_hash: ContentHash,
        node: NodeId,
        now: DateTime<Utc>,
    ) -> Result<Result<(), TicketRefused>, StoreError> {
        self.database
            .write(move |database| {
                let tx = database.connection.transaction().backend()?;
                let row = tx
                    .query_row(
                        "SELECT expires_at, used_by FROM tickets WHERE secret_hash = ?",
                        [secret_hash.to_string()],
                        |row| {
                            Ok((
                                text::<DateTime<Utc>>(row, 0)?,
                                optional_text::<NodeId>(row, 1)?,
                            ))
                        },
                    )
                    .optional()
                    .backend()?;
                let used = match row {
                    None => Err(TicketRefused::Unknown),
                    Some((_, Some(used))) if used == node => Ok(()),
                    Some((_, Some(_))) => Err(TicketRefused::UsedByAnother),
                    Some((expires_at, None)) if now >= expires_at => Err(TicketRefused::Expired),
                    Some((_, None)) => {
                        tx.execute(
                            "UPDATE tickets SET used_by = ? WHERE secret_hash = ?",
                            params![node.to_string(), secret_hash.to_string()],
                        )
                        .backend()?;
                        Ok(())
                    }
                };
                tx.commit().backend()?;
                Ok(used)
            })
            .await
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
    ) -> Result<MemberChange<JoinRefused>, SubmitError> {
        let (name, node) = (member.name.clone(), member.node);
        let body = CommandBody::Join { member, secrets };
        let refused = match self.decide(body, control::join_decision).await? {
            Ok(Joined::Now | Joined::Already) => return Ok(MemberChange::Made),
            Err(JoinRejection::Reseal(_)) => return Ok(MemberChange::Outdated(Outdated)),
            Err(JoinRejection::Removed) => JoinRefused::Removed { node },
            Err(JoinRejection::NameTaken) => JoinRefused::NameTaken { name },
            Err(JoinRejection::MemberDiffers) => JoinRefused::MemberDiffers { node },
            Err(JoinRejection::RelayTaken) => JoinRefused::RelayTaken,
        };
        Ok(MemberChange::Refused(refused))
    }

    /// Have the control plane remove member `node` at `at`, with `secrets` as the Space's
    /// secrets sealed anew.
    ///
    /// `secrets` must hold every secret that holds a value as this store holds them, sealed to
    /// the members that remain; the answer is [`Outdated`] as for [`SqliteStore::join`]. A node
    /// removed meanwhile by another command is removed.
    pub(crate) async fn remove_member(
        &self,
        node: NodeId,
        at: DateTime<Utc>,
        secrets: BTreeMap<SecretName, Resealed>,
    ) -> Result<MemberChange<StillVotes>, SubmitError> {
        let body = CommandBody::RemoveMember { node, at, secrets };
        match self.decide(body, control::remove_member_decision).await? {
            Ok(()) => Ok(MemberChange::Made),
            Err(RemoveMemberRejection::Reseal(_)) => Ok(MemberChange::Outdated(Outdated)),
            Err(RemoveMemberRejection::Votes) => Ok(MemberChange::Refused(StillVotes)),
            // Whoever removes a node read its record here, and no record is ever dropped.
            Err(RemoveMemberRejection::UnknownMember) => Err(StoreError::backend(format!(
                "the control plane has no record of node {node}, which this node holds"
            ))
            .into()),
        }
    }

    /// Have this node declare where the other members reach it: `addresses`, and `relay` when
    /// it runs one.
    ///
    /// Gives its record as the control plane then holds it, or that another member runs a relay
    /// at the URL.
    pub(crate) async fn set_reachability(
        &self,
        addresses: Addresses,
        relay: Option<Relay>,
    ) -> Result<Result<Member, RelayTaken>, SubmitError> {
        let node = self.member.node;
        let body = CommandBody::SetReachability {
            node,
            addresses: addresses.clone(),
            relay: relay.clone(),
        };
        let decision = self
            .decide(body, control::set_reachability_decision)
            .await?;
        match (decision, relay) {
            // Nothing else of a member's record changes after it joined.
            (Ok(()), relay) => Ok(Ok(Member {
                addresses,
                relay,
                ..self.member.clone()
            })),
            (Err(SetReachabilityRejection::RelayTaken), Some(relay)) => {
                Ok(Err(RelayTaken { url: relay.url }))
            }
            // This node is a member, and the control plane refuses a URL only of a declaration
            // that names one.
            (
                Err(
                    rejection @ (SetReachabilityRejection::RelayTaken
                    | SetReachabilityRejection::UnknownMember),
                ),
                _,
            ) => Err(StoreError::backend(format!(
                "the control plane refused this node's declaration of where it is reached as {rejection:?}"
            ))
            .into()),
        }
    }
}
