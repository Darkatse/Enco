//! Changing who the Space's members are, from this node: the one owner that issues tickets and
//! submits the commands that change the members.
//!
//! The member records are the control plane's, and the store keeps the Raft group in step with
//! them; for each change, the vault seals every Space secret anew. A ticket pins its issuer's
//! identity key by hash and carries a one-time secret; the store keeps only the secret's hash. A
//! node that presents one has proven the keys its record names before the host hears of it, and
//! the issuer has proven itself before the secret is sent.
mod applicant;
mod ticket;

pub use applicant::{Answer, Applicant, Refusal};
pub use ticket::{InvalidTicket, Ticket, TicketSecret};

pub use crate::store::{JoinRefused, TicketRefused};

use crate::{
    following::Following,
    link::Link,
    secrets::Vault,
    store::{JoinAttempt, Outdated, SqliteStore},
};
use chrono::Duration;
use enco_core::{ContentHash, DateTime, Member, Utc};
use enco_kernel::{Clock, Store, StoreError};
use serde::Serialize;
use std::sync::Arc;

/// How long a ticket may be used for the first time.
const TICKET_LIFETIME: Duration = Duration::minutes(10);

/// Where this node changes the Space's members: it issues tickets, and has the nodes that present
/// one join.
pub struct Membership {
    store: Arc<SqliteStore>,
    vault: Arc<Vault>,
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
    /// This node declares no address, so a node with a ticket could not dial it.
    #[error("this node declares no address, so a node with a ticket could not dial it")]
    Undialable,
    /// The store failed.
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl Membership {
    /// Membership changes for the Space whose store is `store`: `vault` seals its secrets anew for
    /// each, and tickets expire by `clock`.
    pub fn new(store: Arc<SqliteStore>, vault: Arc<Vault>, clock: Arc<dyn Clock>) -> Self {
        Self {
            store,
            vault,
            clock,
        }
    }

    /// Issue a ticket that lets one new node join the Space for the next ten minutes; the
    /// ticket and until when.
    ///
    /// The issuer is this node as the control plane holds it now, so the ticket names the
    /// record the members dial. Fails when this node declares no address.
    pub async fn issue_ticket(&self) -> Result<Issued, IssueError> {
        let node = self.store.member().node;
        let control = self.store.control_plane().await?;
        let issuer = control
            .members
            .iter()
            .find(|member| member.node == node)
            .cloned();
        let issuer = issuer.ok_or_else(|| {
            StoreError::backend("this node is not among the members of its Space")
        })?;
        let ticket = Ticket::of(&issuer, TicketSecret::generate()).ok_or(IssueError::Undialable)?;
        let expires_at = self.clock.now() + TICKET_LIFETIME;
        self.store
            .issue_ticket(ticket.secret().hash(), expires_at)
            .await?;
        Ok(Issued { ticket, expires_at })
    }

    /// Have `applicant` join the Space, and answer it with the members or why it cannot join.
    ///
    /// The ticket is checked and bound to the node before the join is submitted, so a ticket
    /// is spent only by the node that presented it. Every Space secret is sealed anew to the
    /// members and the joining node, and each member's sealing key is read whether or not a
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
        let mut turn = self.vault.reseal_turn().await?;
        let joined = loop {
            let recipients = turn.members().iter().chain([&member]);
            let secrets = turn.seal_to(recipients)?;
            match self.store.join(member.clone(), secrets).await? {
                JoinAttempt::Joined => break Ok(()),
                JoinAttempt::Refused(refused) => break Err(refused),
                JoinAttempt::Outdated(Outdated) => turn.read_again().await?,
            }
        };
        turn.publish().await?;
        joined?;
        let control = self.store.control_plane().await?;
        Ok(control.members.into())
    }

    /// Answer the nodes that ask to join over `link`, until shutdown.
    pub fn follow(self: Arc<Self>, link: Arc<dyn Link>) -> Following {
        Following::start(|stop| async move {
            loop {
                tokio::select! {
                    () = stop.cancelled() => break,
                    applicant = link.applicant() => match applicant {
                        Some(applicant) => self.join(applicant).await,
                        None => break,
                    },
                }
            }
        })
    }
}
