//! Changing who the Space's members are, and what this node declares of itself.
//!
//! [`Membership`] is the one owner that issues tickets and submits the commands that change the
//! members, and [`OwnRecord`] the one that submits those that change this node's own record.
//!
//! The member records are the control plane's, and the store keeps the Raft group in step with
//! them; for each change of the full nodes, the vault seals every Space secret anew. A ticket pins
//! its issuer's identity key by hash and carries a one-time secret; the store keeps only the
//! secret's hash. A node that presents one has proven the keys its record names before the host
//! hears of it, and the issuer has proven itself before the secret is sent.
mod applicant;
mod own_record;
mod ticket;

pub use applicant::{Answer, Applicant, Refusal};
pub use own_record::{Declaration, DeclareError, Declared, OwnRecord};
pub use ticket::{InvalidTicket, RelayPass, Relayed, Ticket, TicketSecret};

pub use crate::store::{DeclarationRefused, JoinRefused, StillVotes, TicketRefused};

use crate::{
    following::Following,
    link::Link,
    secrets::{MemberChangeError, Vault},
    store::{FullNodeStore, SecretRecipient},
};
use chrono::Duration;
use enco_core::{ContentHash, DateTime, Member, NodeName, Utc};
use enco_kernel::{Clock, RemovedNode, StoreError};
use serde::Serialize;
use std::sync::Arc;

/// How long a ticket may be used for the first time.
const TICKET_LIFETIME: Duration = Duration::minutes(10);

/// Where this node changes the Space's members: it issues tickets, has the nodes that present one
/// join, and removes members.
pub struct Membership {
    store: Arc<FullNodeStore>,
    vault: Arc<Vault>,
    link: Arc<dyn Link>,
    clock: Arc<dyn Clock>,
}

/// A ticket as it is issued, and until when a node may use it for the first time.
#[derive(Debug, Serialize)]
pub struct Issued {
    /// The ticket itself, which the owner passes to the new node.
    pub ticket: Ticket,
    /// Until when a node may use it for the first time.
    pub expires_at: DateTime<Utc>,
}

/// Why no ticket could be issued.
#[derive(Debug, thiserror::Error)]
pub enum IssueError {
    /// This node declares no address and the Space runs no relay, so a node with a ticket could
    /// not reach it.
    #[error(
        "this node declares no address and the Space runs no relay, so a node with a ticket could not reach it; declare an address or a relay with `enco node set`"
    )]
    Undialable,
    /// The store failed.
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// Why a member was not removed from the Space.
#[derive(Debug, thiserror::Error)]
pub enum RemoveError {
    /// No member of the Space has the name.
    #[error(
        "no member of the Space is named {name}; its members are {}",
        list(members)
    )]
    NotAMember {
        /// The name asked for.
        name: NodeName,
        /// The names the members have.
        members: Vec<NodeName>,
    },
    /// The name is this node's, and the removal of a node ends what it hears of the Space, the
    /// answer to its own command included.
    #[error("{name} is this node, which does not remove itself; another member can remove it")]
    ThisNode {
        /// This node's name.
        name: NodeName,
    },
    /// The control plane did not remove the member, which votes.
    #[error("{name} was not removed: {refused}")]
    StillVotes {
        /// The member's name.
        name: NodeName,
        /// Why not.
        refused: StillVotes,
    },
    /// The Space's secrets could not be sealed anew, or this node has no decision on the removal.
    #[error(transparent)]
    Change(#[from] MemberChangeError),
    /// This node's store failed.
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl Membership {
    /// Membership changes for the Space whose store is `store`.
    ///
    /// `vault` seals its secrets anew for each, `link` hears the nodes that ask to join, and
    /// tickets expire by `clock`.
    pub fn new(
        store: Arc<FullNodeStore>,
        vault: Arc<Vault>,
        link: Arc<dyn Link>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            store,
            vault,
            link,
            clock,
        }
    }

    /// Issue a ticket that lets one new node join the Space for the next ten minutes; the
    /// ticket and until when.
    ///
    /// The issuer is this node as the control plane holds it now, so the ticket names the
    /// addresses it declares and the relays the members run. Fails when this node declares no
    /// address and the Space runs no relay.
    pub async fn issue_ticket(&self) -> Result<Issued, IssueError> {
        let space = self.store.space();
        let control = space.control_plane().await?;
        let issuer = space.own_record(&control)?;
        let expires_at = self.clock.now() + TICKET_LIFETIME;
        let relays = control
            .members
            .iter()
            .filter_map(|member| member.relay.clone());
        let relayed = Relayed::new(relays.collect(), self.link.relay_pass(expires_at));
        let ticket =
            Ticket::of(issuer, relayed, TicketSecret::generate()).ok_or(IssueError::Undialable)?;
        self.store
            .issue_ticket(ticket.secret().hash(), expires_at)
            .await?;
        Ok(Issued { ticket, expires_at })
    }

    /// Have `applicant` join the Space, and answer it with the members or why it cannot join.
    ///
    /// The ticket is checked and bound to the node before the join is submitted, so a ticket
    /// is spent only by the node that presented it. When a full node joins, every Space secret is
    /// sealed anew to the full nodes and to it, and each sealing key is read whether or not a
    /// secret holds a value: a node whose key this store cannot seal to does not join. A node
    /// that is a member under the same record joins again without a change.
    pub async fn join(&self, applicant: Applicant) {
        let answer = self
            .joined(applicant.ticket, applicant.member().clone())
            .await;
        if let Err(Refusal::Unable { reason }) = &answer {
            tracing::warn!(%reason, "a node with a ticket could not join");
        }
        applicant.answer(answer);
    }

    /// The answer for the node `member` presenting a ticket whose secret hashes to `ticket`:
    /// the members as the control plane then holds them, or why it cannot join.
    async fn joined(&self, ticket: ContentHash, member: Member) -> Answer {
        let node = member.node;
        self.store
            .use_ticket(ticket, node, self.clock.now())
            .await??;
        let joining: Option<SecretRecipient> = member.as_full().map(Into::into);
        let with_it = |full: &[SecretRecipient]| [full, joining.as_slice()].concat();
        let join = |secrets| self.store.join(member.clone(), secrets);
        self.vault.change_members(with_it, join).await??;
        let control = self.store.space().control_plane().await?;
        Ok(control.members.into())
    }

    /// Remove the member named `name` from the Space; the removed node, with the secrets it still
    /// knows.
    ///
    /// When it was a full node, every Space secret is sealed anew to those that remain, which takes
    /// back no value the node has read: those it knows are to be replaced. The node stops once it
    /// learns of its removal, which this does not wait for. Fails when no member has the name, for
    /// this node itself, for a member that votes, and when no decision on it reaches this node.
    pub async fn remove(&self, name: &NodeName) -> Result<RemovedNode, RemoveError> {
        let members = self.store.space().control_plane().await?.members;
        let Some(member) = members.iter().find(|member| member.name == *name) else {
            return Err(RemoveError::NotAMember {
                name: name.clone(),
                members: members.into_iter().map(|member| member.name).collect(),
            });
        };
        let node = member.node;
        if node == self.store.member().node {
            return Err(RemoveError::ThisNode { name: name.clone() });
        }
        let without_it = |full: &[SecretRecipient]| {
            let remain = full.iter().filter(|full| full.node != node);
            remain.cloned().collect()
        };
        let at = self.clock.now();
        let remove = |secrets| self.store.remove_member(node, at, secrets);
        self.vault
            .change_members(without_it, remove)
            .await?
            .map_err(|refused| RemoveError::StillVotes {
                name: name.clone(),
                refused,
            })?;
        let removed = self.store.space().control_plane().await?.removed;
        let removed = removed.into_iter().find(|removed| removed.node == node);
        removed.ok_or_else(|| {
            StoreError::backend(format!("node {node} was removed and has no record")).into()
        })
    }

    /// Answer the nodes that ask to join over the link, until shutdown.
    pub fn follow(self: Arc<Self>) -> Following {
        Following::start(|stop| async move {
            loop {
                tokio::select! {
                    () = stop.cancelled() => break,
                    applicant = self.link.applicant() => match applicant {
                        Some(applicant) => self.join(applicant).await,
                        None => break,
                    },
                }
            }
        })
    }
}

fn list(names: &[NodeName]) -> String {
    let names: Vec<_> = names.iter().map(NodeName::as_str).collect();
    names.join(", ")
}
