//! Changing who the Space's members are and where this node is reached, from this node.
//!
//! This is the one owner that issues tickets and submits the commands that change the members
//! and this node's own record.
//!
//! The member records are the control plane's, and the store keeps the Raft group in step with
//! them; for each change, the vault seals every Space secret anew. A ticket pins its issuer's
//! identity key by hash and carries a one-time secret; the store keeps only the secret's hash. A
//! node that presents one has proven the keys its record names before the host hears of it, and
//! the issuer has proven itself before the secret is sent.
mod applicant;
mod ticket;

pub use applicant::{Answer, Applicant, Refusal};
pub use ticket::{InvalidTicket, RelayPass, Relayed, Ticket, TicketSecret};

pub use crate::store::{JoinRefused, RelayTaken, TicketRefused};

use crate::{
    following::Following,
    link::{Link, LinkState, RelayCertError, RelayState, Unserved},
    secrets::Vault,
    store::{JoinAttempt, Outdated, SqliteStore},
};
use chrono::Duration;
use enco_core::{Addresses, ContentHash, DateTime, Member, NodeId, RelayUrl, Utc};
use enco_kernel::{Clock, Store, StoreError, SubmitError};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};
use tokio::sync::Mutex;

/// How long a ticket may be used for the first time.
const TICKET_LIFETIME: Duration = Duration::minutes(10);

/// Where this node changes the Space's members and its own record: it issues tickets, has the
/// nodes that present one join, and declares where this node is reached.
pub struct Membership {
    store: Arc<SqliteStore>,
    vault: Arc<Vault>,
    link: Arc<dyn Link>,
    clock: Arc<dyn Clock>,
    /// Held across each change of this node's record, which is worked out from the record the
    /// change before it left.
    declaring: Mutex<()>,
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

/// What a declaration of where this node is reached does to the relay it runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum RelayChange {
    /// Keep the relay it runs, or keep running none.
    Keep,
    /// Run a relay at `url`.
    Run {
        /// Where the relay listens, and where the other members reach it.
        url: RelayUrl,
    },
    /// Run no relay.
    Stop,
}

/// Why this node's declaration of where it is reached was not recorded.
#[derive(Debug, thiserror::Error)]
pub enum SetReachabilityError {
    /// Another member already runs a relay at the URL.
    #[error(transparent)]
    RelayTaken(#[from] RelayTaken),
    /// The certificate of the relay could not be issued.
    #[error(transparent)]
    Certificate(#[from] RelayCertError),
    /// The control plane did not decide the declaration, or this node's store failed.
    #[error(transparent)]
    Submit(#[from] SubmitError),
}

/// This node's record after it declared where it is reached.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UpdatedReachability {
    /// The record as the control plane holds it now.
    pub member: Member,
    /// The UDP ports the record declares that this node did not bind when Enco started, in
    /// ascending order; Enco binds them once it restarts.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unbound_ports: Vec<u16>,
}

/// The Space's members, and how this node stands with each and with the relay each runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ListedNodes {
    /// This node's identity.
    pub this_node: NodeId,
    /// Every member as the control plane holds them, in node-identity order.
    pub members: Vec<Member>,
    /// How this node's link stands with each other member it knows.
    pub links: BTreeMap<NodeId, LinkState>,
    /// How this node stands with the relay each member's record declares.
    pub relays: BTreeMap<NodeId, RelayState>,
    /// What this node's record declares that it does not serve now; absent when it serves
    /// everything.
    #[serde(skip_serializing_if = "Unserved::is_empty")]
    pub unserved: Unserved,
}

impl Membership {
    /// Membership changes for the Space whose store is `store`.
    ///
    /// `vault` seals its secrets anew for each, `link` hears the nodes that ask to join and keeps
    /// this node's relay key, and tickets expire by `clock`.
    pub fn new(
        store: Arc<SqliteStore>,
        vault: Arc<Vault>,
        link: Arc<dyn Link>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            store,
            vault,
            link,
            clock,
            declaring: Mutex::new(()),
        }
    }

    /// The Space's members as the control plane holds them now, and how this node stands with
    /// each and with the relay each runs.
    pub async fn list(&self) -> Result<ListedNodes, StoreError> {
        let members = self.store.control_plane().await?.members;
        let (this_node, unserved) = {
            let own = own(&members, self.store.member().node)?;
            (own.node, self.link.unserved(own))
        };
        Ok(ListedNodes {
            this_node,
            members,
            links: self.link.states(),
            relays: self.link.relays(),
            unserved,
        })
    }

    /// Declare where this node is reached: at `addresses`, and through the relay as `relay`
    /// changes it.
    ///
    /// When `addresses` is none, the addresses it declares stay. A relay gets a certificate of
    /// this node's relay key; one at the URL it runs already keeps its certificate. Declarations
    /// are made one at a time, so what one leaves as it is stays as the one before it declared.
    /// Fails when another member runs a relay at the URL, when the certificate cannot be issued,
    /// and when the control plane does not decide the declaration.
    pub async fn set_reachability(
        &self,
        addresses: Option<Addresses>,
        relay: RelayChange,
    ) -> Result<UpdatedReachability, SetReachabilityError> {
        let _declaring = self.declaring.lock().await;
        let members = self
            .store
            .control_plane()
            .await
            .map_err(SubmitError::from)?
            .members;
        let own = own(&members, self.store.member().node).map_err(SubmitError::from)?;
        let addresses = addresses.unwrap_or_else(|| own.addresses.clone());
        let relay = match relay {
            RelayChange::Keep => own.relay.clone(),
            RelayChange::Run { url } => {
                Some(self.link.relay_record(url, own.relay.as_ref()).await?)
            }
            RelayChange::Stop => None,
        };
        let member = self.store.set_reachability(addresses, relay).await??;
        let unbound_ports = self.link.unserved(&member).unbound_ports;
        Ok(UpdatedReachability {
            member,
            unbound_ports,
        })
    }

    /// Issue a ticket that lets one new node join the Space for the next ten minutes; the
    /// ticket and until when.
    ///
    /// The issuer is this node as the control plane holds it now, so the ticket names the
    /// addresses it declares and the relays the members run. Fails when this node declares no
    /// address and the Space runs no relay.
    pub async fn issue_ticket(&self) -> Result<Issued, IssueError> {
        let control = self.store.control_plane().await?;
        let issuer = own(&control.members, self.store.member().node)?;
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

/// This node's record among `members`; a fault of the store when it is not there.
fn own(members: &[Member], node: NodeId) -> Result<&Member, StoreError> {
    members
        .iter()
        .find(|member| member.node == node)
        .ok_or_else(|| StoreError::backend("this node is not among the members of its Space"))
}
