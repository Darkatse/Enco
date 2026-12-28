//! The exchange with which a node joins a Space by presenting a ticket's secret to the member
//! that issued it.
//!
//! The node sends the secret only once the member proved itself on the connection.
//!
//! The exchange runs on the first stream of the connection, which the joining node opens, and
//! each end makes every statement in bytes:
//!
//! 1. The node sends its version.
//! 2. The member sends its version, and nothing more when the two differ. Otherwise it sends
//!    its identity key and its claim.
//! 3. The node sends nothing unless the key is the one its ticket names and the claim proves
//!    its holder on this connection: the secret goes to the member the ticket was issued for,
//!    and to nothing else. To that member it sends the secret, its own claim, and its record.
//! 4. The member closes without a statement when the node's claim does not prove its record.
//!    Otherwise it answers the host's verdict: the members of the Space as it now holds them,
//!    or why the node is refused.
use crate::{
    binding::{BindError, bound},
    endpoint::parse_id,
    exchange::{
        self, Incomplete, ThisNode, exported, incomplete, parted, read, settle, version, write,
    },
    frame,
    identity::IdentityPublic,
    keys::{KeyFiles, Keys},
    link::IrohLink,
    proof::{Claim, Exported},
    record::Record,
    relay::{PinnedRelays, iroh_relay_url, parse_certificate},
};
use enco_core::{IdentityKey, Member};
use enco_host::{
    KnownNodes,
    key_file::KeyError,
    link::MESSAGE_MAX_BYTES,
    membership::{Applicant, Refusal, Relayed, Ticket, TicketSecret},
};
use enco_space::SpaceVersion;
use iroh::{
    Endpoint, EndpointAddr, TransportAddr,
    endpoint::{Connection, RecvStream},
};
use std::{collections::BTreeMap, sync::Arc};
use tokio::sync::{mpsc, watch};

/// The protocol name of the join exchange, which the endpoint accepts beside the members' own.
pub(crate) const JOIN_ALPN: &[u8] = b"enco/join";

/// The label under which both ends export the connection value a joining claim is bound to.
const LABEL: &[u8] = b"enco space join proof";

/// How long the member's identity key may be.
const KEY_MAX_BYTES: usize = 16 * 1024;

/// How long the joining node's record may be.
const RECORD_MAX_BYTES: usize = 64 * 1024;

/// Where the applicants that arrive wait for the host.
pub(crate) type Applicants = mpsc::UnboundedSender<Applicant>;

/// Why a join failed: at the joining node, before or in the exchange; at the member, in the
/// exchange.
#[derive(Debug, thiserror::Error)]
pub enum JoinFailure {
    /// The node's key files could not be opened, or do not hold the keys its record names.
    #[error(transparent)]
    Keys(#[from] KeyError),
    /// The endpoint could not be bound, for example because a declared port is in use.
    #[error(transparent)]
    Bind(#[from] BindError),
    /// No connection came to be or the exchange on it did not complete.
    #[error("no exchange with the other end was completed: {reason}")]
    NoConnection {
        /// What went wrong.
        reason: String,
    },
    /// The two ends do not speak one Space version.
    #[error("the other end speaks Space version {}, this node {}", theirs.0, ours.0)]
    SpaceVersion {
        /// The version this node speaks.
        ours: SpaceVersion,
        /// The version the other end speaks.
        theirs: SpaceVersion,
    },
    /// The other end did not prove the keys it claims.
    #[error("the other end did not prove that it holds the keys it is known by")]
    Unproven,
    /// The member did not have the node join.
    #[error(transparent)]
    Refused(#[from] Refusal),
}

impl From<Incomplete> for JoinFailure {
    fn from(incomplete: Incomplete) -> Self {
        JoinFailure::NoConnection {
            reason: incomplete.to_string(),
        }
    }
}

impl ThisNode {
    /// Present `ticket` and the record `own` on `connection`, which this node dialed to the
    /// member that issued the ticket; the members the member answers with.
    ///
    /// The dialing end closes the connection once the exchange is over, whatever its outcome.
    pub(crate) async fn present(
        &self,
        connection: &Connection,
        ticket: &Ticket,
        own: &Member,
    ) -> Result<Vec<Member>, JoinFailure> {
        let exchange = async {
            let exported = exported(connection, LABEL)?;
            let (mut send, mut recv) = connection.open_bi().await.map_err(incomplete)?;
            write(&mut send, &self.version()).await?;
            let theirs = version(&mut recv).await?;
            if theirs != self.space {
                return Err(self.version_failure(theirs));
            }
            let key = read_key(&mut recv).await?;
            let claim = exchange::claim(&mut recv).await?;
            let proven = ticket.names(&key)
                && claim
                    .as_ref()
                    .is_some_and(|claim| proves(claim, &key, &exported));
            if !proven {
                return Err(JoinFailure::Unproven);
            }
            let mut opening = ticket.secret().as_bytes().to_vec();
            opening.extend(self.claim(&exported)?.encode());
            write(&mut send, &opening).await?;
            let record = serde_json::to_vec(own).map_err(incomplete)?;
            frame::write(&mut send, &record, RECORD_MAX_BYTES)
                .await
                .map_err(incomplete)?;
            let answer = frame::read(&mut recv, MESSAGE_MAX_BYTES)
                .await
                .map_err(incomplete)?;
            let answer: Result<Vec<Member>, Refusal> =
                serde_json::from_slice(&answer).map_err(incomplete)?;
            Ok(answer?)
        };
        let outcome = settle(connection, exchange).await;
        // The dialing end closes, whatever the exchange came to.
        connection.close(exchange::DONE, b"");
        outcome
    }

    /// Hear the join exchange on `connection`, which the joining node dialed, and hand the
    /// applicant to the host through `applicants`; the host's answer is sent back.
    ///
    /// A node that does not prove itself is closed at once and without a statement: nothing
    /// this end wrote waits to be read.
    pub(crate) async fn hear(
        &self,
        connection: &Connection,
        applicants: &Applicants,
    ) -> Result<(), JoinFailure> {
        let exchange = async {
            let exported = exported(connection, LABEL)?;
            let (mut send, mut recv) = connection.accept_bi().await.map_err(incomplete)?;
            let theirs = version(&mut recv).await?;
            write(&mut send, &self.version()).await?;
            if theirs != self.space {
                parted(connection).await;
                return Err(self.version_failure(theirs));
            }
            let key = self.identity.public();
            frame::write(&mut send, key.as_str().as_bytes(), KEY_MAX_BYTES)
                .await
                .map_err(incomplete)?;
            write(&mut send, &self.claim(&exported)?.encode()).await?;
            let mut secret = [0; 32];
            read(&mut recv, &mut secret).await?;
            let claim = exchange::claim(&mut recv).await?;
            let record = frame::read(&mut recv, RECORD_MAX_BYTES)
                .await
                .map_err(incomplete)?;
            let member: Member = serde_json::from_slice(&record).map_err(incomplete)?;
            let proven = Record::read(&member)
                .ok()
                .zip(claim)
                .is_some_and(|(record, claim)| {
                    record.admits(connection.remote_id(), &exported, &claim)
                });
            if !proven {
                return Err(JoinFailure::Unproven);
            }
            let secret = TicketSecret::from_bytes(secret);
            let (applicant, answered) = Applicant::new(&secret, member);
            applicants
                .send(applicant)
                .map_err(|_| incomplete("the host takes no applicants"))?;
            let answer = answered
                .await
                .map_err(|_| incomplete("the host let go of the applicant"))?;
            let answer: Result<&[Member], &Refusal> = answer.as_ref().map(|members| &**members);
            let answer = serde_json::to_vec(&answer).map_err(incomplete)?;
            frame::write(&mut send, &answer, MESSAGE_MAX_BYTES)
                .await
                .map_err(incomplete)?;
            parted(connection).await;
            Ok(())
        };
        settle(connection, exchange).await
    }

    fn version_failure(&self, theirs: SpaceVersion) -> JoinFailure {
        JoinFailure::SpaceVersion {
            ours: self.space,
            theirs,
        }
    }
}

/// Whether `claim` proves the holder of `key` on the connection that exported `exported`.
fn proves(claim: &Claim, key: &IdentityKey, exported: &Exported) -> bool {
    IdentityPublic::parse(key).is_ok_and(|public| claim.proves(&public, exported))
}

/// The identity key the other end sends next, as a frame of its text.
async fn read_key(recv: &mut RecvStream) -> Result<IdentityKey, JoinFailure> {
    let key = frame::read(recv, KEY_MAX_BYTES).await.map_err(incomplete)?;
    let key = std::str::from_utf8(&key).map_err(incomplete)?;
    Ok(IdentityKey::new(key.to_owned()))
}

impl IrohLink {
    /// Have the node whose record is `own` join the Space of the member that issued `ticket`,
    /// and bind its link to the members that member answers with.
    ///
    /// The keys in `files` must be the ones `own` names. The node dials the member at the
    /// addresses the ticket carries and through the relays it names; it presents the ticket's
    /// secret once the member proved itself on the connection, and is refused or answered with
    /// the Space's members. The link is bound over the endpoint the exchange ran on; it meets no
    /// member beyond those given, since the node's store gives its members once it serves. The
    /// link presents the ticket's pass to every relay, as the exchange did: a relay lets the
    /// node through by it until the relay knows the node as a member or the pass expires. Fails
    /// when the keys do not open or do not match `own`, when the endpoint does not bind, when no
    /// exchange with the member is completed, when the member speaks another Space version or
    /// does not prove itself, and when the member did not have the node join; a failed join
    /// closes the endpoint.
    pub async fn join(
        files: &KeyFiles,
        space: SpaceVersion,
        ticket: &Ticket,
        own: &Member,
    ) -> Result<Self, JoinFailure> {
        let Keys {
            node,
            identity,
            endpoint,
            relay_key,
        } = Keys::open(files, own)?;
        // The node is no member yet: the relays let it through by the ticket's pass.
        let pinned = PinnedRelays::new(ticket.relayed().map(|relayed| relayed.pass().clone()));
        let endpoint = bound(endpoint, &own.addresses, &pinned).await?;
        let this = ThisNode {
            node,
            identity,
            space,
        };
        let joined = async {
            through(&endpoint, &pinned, ticket.relayed()).await?;
            let endpoint_id = parse_id(ticket.endpoint())
                .map_err(|reason| JoinFailure::NoConnection { reason })?;
            let direct = ticket.addresses().iter().map(TransportAddr::Ip);
            let relayed = pinned.urls().into_iter().map(TransportAddr::Relay);
            let address = EndpointAddr::from_parts(endpoint_id, direct.chain(relayed));
            let connection = endpoint
                .connect(address, JOIN_ALPN)
                .await
                .map_err(|error| JoinFailure::NoConnection {
                    reason: format!("{error:#}"),
                })?;
            this.present(&connection, ticket, own).await
        };
        match joined.await {
            Ok(members) => {
                let (_, given) = watch::channel(Arc::new(KnownNodes {
                    members,
                    ..KnownNodes::default()
                }));
                Ok(Self::start(this, endpoint, relay_key, pinned, given).await)
            }
            Err(failure) => {
                endpoint.close().await;
                Err(failure)
            }
        }
    }
}

/// Have `endpoint` reach a ticket's issuer through the relays `relayed` names: pin each to the
/// certificate the ticket declares for it.
async fn through(
    endpoint: &Endpoint,
    pinned: &PinnedRelays,
    relayed: Option<&Relayed>,
) -> Result<(), JoinFailure> {
    let Some(relayed) = relayed else {
        return Ok(());
    };
    let mut relays = BTreeMap::new();
    for relay in relayed.relays() {
        let certificate = parse_certificate(&relay.certificate)
            .map_err(|reason| JoinFailure::NoConnection { reason })?;
        relays.insert(iroh_relay_url(&relay.url), certificate);
    }
    pinned.update(endpoint, relays).await;
    Ok(())
}
