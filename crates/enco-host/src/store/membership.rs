//! What `Membership` keeps and submits in the store: the tickets this node issued, and the
//! commands that change the Space's members and this node's record.
//!
//! What a node brings to become a member is here too.
//!
//! Only the hash of a ticket's secret is kept: a node that presents one proves it with the
//! secret itself, which never passes through the store.
use super::{
    BackendResult, Database, FullNodeStore, KnownNodes, Outdated, SpaceStore, control,
    database::{self, DeclaredUptime},
};
use crate::sqlite::{optional_text, text, timestamp};
use chrono::{DateTime, Utc};
use enco_core::{
    Addresses, CommandId, ContentHash, EndpointId, IdentityKey, Member, MemberKind, NodeId,
    NodeName, Relay, RelayUrl, SecretName, Uptime,
};
use enco_kernel::{CommandEffect, StoreError, SubmitError};
use enco_space::{
    CommandBody, JoinRejection, Joined, RelayChange, RemoveMemberRejection, Resealed,
    SetVotersRejection, UpdateMemberRejection,
};
use rusqlite::{OptionalExtension, params};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

/// How long a node waits for a change of the voters to be carried out.
const VOTERS_WAIT: Duration = Duration::from_secs(30);

/// What a node brings to a Space besides its identity, whether it founds the Space or joins
/// it.
#[derive(Debug, Clone)]
pub struct Entrant {
    /// The node's name in the Space.
    pub name: NodeName,
    /// What it is to be a member for; a node that founds a Space is a full node.
    pub kind: MemberKind,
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
            kind,
            identity_key,
            endpoint,
            addresses,
        } = self;
        Member {
            node,
            name,
            kind,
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

/// Why the control plane recorded nothing of what this node declared of itself.
#[derive(Debug, thiserror::Error)]
pub enum DeclarationRefused {
    /// Another member runs a relay there.
    #[error("another member of the Space already runs a relay at {url}")]
    RelayTaken {
        /// Where this node would have run its relay.
        url: RelayUrl,
    },
    /// An uptime was declared, and this node is a witness.
    #[error("this node only votes, so it always counts as always on")]
    OnlyVotes,
}

/// The control plane did not remove the member: it votes on the order of commands.
#[derive(Debug, thiserror::Error)]
#[error(
    "it votes on what your Space decides, and a node that votes cannot be removed; name others in its place first, with `enco node voters`"
)]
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

impl FullNodeStore {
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
    /// When `member` is a full node, `secrets` must hold every secret that holds a value as this
    /// store holds them, sealed to the full nodes and `member`; for a witness there are none. Since
    /// any member hands commands to the control plane, a secret may be set or removed, or the full
    /// nodes change, between that read and this command: the answer is [`Outdated`] then, and
    /// nothing was recorded.
    pub(crate) async fn join(
        &self,
        member: Member,
        secrets: BTreeMap<SecretName, Resealed>,
    ) -> Result<MemberChange<JoinRefused>, SubmitError> {
        let (name, node) = (member.name.clone(), member.node);
        let body = CommandBody::Join { member, secrets };
        let refused = match self.space.decide(body, control::join_decision).await? {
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
    /// When it is a full node, `secrets` must hold every secret that holds a value as this store
    /// holds them, sealed to the full nodes that remain; for a witness there are none. The answer
    /// is [`Outdated`] as for [`FullNodeStore::join`]. A node removed meanwhile by another command
    /// is removed.
    pub(crate) async fn remove_member(
        &self,
        node: NodeId,
        at: DateTime<Utc>,
        secrets: BTreeMap<SecretName, Resealed>,
    ) -> Result<MemberChange<StillVotes>, SubmitError> {
        let body = CommandBody::RemoveMember { node, at, secrets };
        match self
            .space
            .decide(body, control::remove_member_decision)
            .await?
        {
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
}

impl SpaceStore {
    /// Have the control plane record that exactly `voters` vote, or say why it refused.
    ///
    /// The Raft group follows this: [`SpaceStore::until_voters_settled`] waits for it.
    pub(crate) async fn set_voters(
        &self,
        voters: BTreeSet<NodeId>,
    ) -> Result<Result<(), SetVotersRejection>, SubmitError> {
        let body = CommandBody::SetVoters { voters };
        self.decide(body, control::set_voters_decision).await
    }

    /// Wait a while until those the control plane has recorded as voters are the ones that vote.
    ///
    /// Until then a majority of those that voted before is needed as well. Whether it came about is
    /// in [`KnownNodes::voters_changing`].
    pub(crate) async fn until_voters_settled(&self) {
        self.nodes_come_to(|nodes| !nodes.voters_changing()).await;
    }

    /// Wait a while until nothing takes the vote of `node` any more; whether that came about.
    ///
    /// A node stops once it learns that it was removed. The log does not say how far the Raft group
    /// has come, so no decision could refuse to remove one whose vote is still needed: the others
    /// would never come to a majority again.
    pub(crate) async fn until_vote_unneeded(&self, node: NodeId) -> bool {
        self.nodes_come_to(|nodes| !nodes.quorums.include(node))
            .await
    }

    /// Wait for at most [`VOTERS_WAIT`] until `settled` holds of the nodes as this one has applied
    /// them; whether it does.
    async fn nodes_come_to(&self, settled: impl Fn(&KnownNodes) -> bool) -> bool {
        let mut nodes = self.published.applied_nodes();
        let come = nodes.wait_for(|nodes| settled(nodes));
        matches!(tokio::time::timeout(VOTERS_WAIT, come).await, Ok(Ok(_)))
    }

    /// Have the control plane record what this node declares of itself, all of it or, when it
    /// answers why it refused, nothing; what is not given stays as it was.
    ///
    /// The others may go by a new uptime before this node hears of it. So until the one that it
    /// declared is decided here, this node goes by the shorter of the two, and declares no other: it
    /// declares one at a time, and fails while what came of the last cannot be known.
    pub(crate) async fn declare(
        &self,
        addresses: Option<Addresses>,
        relay: RelayChange<Relay>,
        uptime: Option<Uptime>,
    ) -> Result<Result<(), DeclarationRefused>, SubmitError> {
        let body = CommandBody::UpdateMember {
            node: self.member.node,
            addresses,
            relay,
            uptime,
        };
        let _declaring = self.declaring.lock().await;
        let command = CommandId::new();
        if let Some(uptime) = uptime {
            self.withdraw_declared_uptime().await?;
            let declared = DeclaredUptime { command, uptime };
            self.set_declared_uptime(Some(declared)).await?;
        }
        let deciding = self.decide_as(command, body, control::update_member_decision);
        let decided = deciding.await;
        // When this node's store failed, the command may have been handed over before that.
        let nothing_happened = matches!(
            &decided,
            Err(SubmitError::Control(error)) if error.effect() == CommandEffect::Nothing
        );
        if uptime.is_some() && nothing_happened {
            self.set_declared_uptime(None).await?;
        }
        let refused = match decided? {
            Ok(()) => return Ok(Ok(())),
            Err(UpdateMemberRejection::RelayTaken { url }) => {
                DeclarationRefused::RelayTaken { url }
            }
            Err(UpdateMemberRejection::Witness) => DeclarationRefused::OnlyVotes,
            Err(UpdateMemberRejection::UnknownMember) => {
                return Err(StoreError::backend(
                    "the control plane has no member with this node's identity",
                )
                .into());
            }
        };
        Ok(Err(refused))
    }

    /// Withdraw the uptime this node declared last, unless it was decided before; either way there is
    /// a decision on it here then.
    async fn withdraw_declared_uptime(&self) -> Result<(), SubmitError> {
        let declared = self.database.read(database::declared_uptime).await?;
        if let Some(DeclaredUptime { command, .. }) = declared {
            self.decide_as(command, CommandBody::Withdraw, |_, _| Ok(()))
                .await?;
        }
        Ok(())
    }

    async fn set_declared_uptime(
        &self,
        declared: Option<DeclaredUptime>,
    ) -> Result<(), StoreError> {
        let write = move |database: &mut Database| {
            database::set_declared_uptime(&database.connection, declared.as_ref())
        };
        self.database.write(write).await
    }
}
