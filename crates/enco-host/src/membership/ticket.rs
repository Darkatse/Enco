//! A ticket: what a new node presents to join, and what it proves the issuer with.
use data_encoding::BASE64URL_NOPAD;
use enco_core::{Addresses, ContentHash, EndpointId, IdentityKey, Member, Relay};
use serde::{Deserialize, Serialize, Serializer};
use std::fmt;

/// What the text of a ticket begins with.
const PREFIX: &str = "enco-ticket:";

/// The secret a ticket carries, which its holder presents to the issuer.
///
/// It is never written down by the issuer's store, which keeps only its hash, and nothing
/// prints it but the ticket's text form the owner passes on.
#[derive(Clone)]
pub struct TicketSecret([u8; 32]);

impl TicketSecret {
    /// A new secret, from the process's cryptographically secure generator, seeded by the
    /// system.
    pub fn generate() -> Self {
        Self(rand::random())
    }

    /// The secret these 32 bytes are.
    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// The secret's bytes.
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// The hash the issuer's store keeps of this secret.
    pub fn hash(&self) -> ContentHash {
        ContentHash::of(&self.0)
    }
}

impl fmt::Debug for TicketSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TicketSecret(..)")
    }
}

/// A pass that has the Space's relays let through a node that holds one of a member's tickets,
/// until the ticket's first use is due.
///
/// A member signs it, and a member's relay checks it against the signer's record. Its text
/// belongs to the link, which alone writes and reads it; it is a bearer credential, so nothing
/// prints it but the ticket's text form.
#[derive(Clone, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RelayPass(String);

impl RelayPass {
    /// The pass written as `text`, which only a link writes and reads.
    pub fn new(text: String) -> Self {
        Self(text)
    }

    /// The pass as text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for RelayPass {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RelayPass(..)")
    }
}

/// The Space's relays a ticket names, through which its holder reaches the issuer, and the pass
/// that has them let it through.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Relayed {
    relays: Vec<Relay>,
    pass: RelayPass,
}

impl Relayed {
    /// The relays `relays`, which `pass` lets a ticket's holder through; none when there are
    /// none.
    pub fn new(relays: Vec<Relay>, pass: RelayPass) -> Option<Self> {
        (!relays.is_empty()).then_some(Self { relays, pass })
    }

    /// The relays, at least one, each with the certificate its member's record declares.
    pub fn relays(&self) -> &[Relay] {
        &self.relays
    }

    /// The pass to present to the relays.
    pub fn pass(&self) -> &RelayPass {
        &self.pass
    }
}

/// What a member issues and a new node presents: where to reach the issuer, how to know it,
/// and the one-time secret.
///
/// The ticket pins the issuer's identity key by hash, so a node that holds one joins the Space
/// of the member that issued it and of no one else. It names the issuer's addresses, the Space's
/// relays, or both.
#[derive(Clone)]
pub struct Ticket {
    endpoint: EndpointId,
    addresses: Addresses,
    relayed: Option<Relayed>,
    identity: ContentHash,
    secret: TicketSecret,
}

/// The ticket as its text form carries it.
#[derive(Serialize, Deserialize)]
struct Carried {
    endpoint: EndpointId,
    addresses: Addresses,
    #[serde(skip_serializing_if = "Option::is_none")]
    relayed: Option<Relayed>,
    identity: ContentHash,
    secret: String,
}

impl TryFrom<Carried> for Ticket {
    type Error = InvalidTicket;

    fn try_from(carried: Carried) -> Result<Self, Self::Error> {
        let relayed = carried
            .relayed
            .map(|relayed| {
                Relayed::new(relayed.relays, relayed.pass).ok_or_else(|| {
                    InvalidTicket("the ticket carries a relay pass and no relay".into())
                })
            })
            .transpose()?;
        if carried.addresses.is_empty() && relayed.is_none() {
            return Err(InvalidTicket(
                "the ticket names neither an address nor a relay of its issuer".into(),
            ));
        }
        let secret = data_encoding::HEXLOWER
            .decode(carried.secret.as_bytes())
            .ok()
            .and_then(|bytes| <[u8; 32]>::try_from(bytes).ok());
        let Some(secret) = secret else {
            return Err(InvalidTicket("the ticket's secret is not 32 bytes".into()));
        };
        Ok(Self {
            endpoint: carried.endpoint,
            addresses: carried.addresses,
            relayed,
            identity: carried.identity,
            secret: TicketSecret::from_bytes(secret),
        })
    }
}

impl From<&Ticket> for Carried {
    fn from(ticket: &Ticket) -> Self {
        Self {
            endpoint: ticket.endpoint.clone(),
            addresses: ticket.addresses.clone(),
            relayed: ticket.relayed.clone(),
            identity: ticket.identity,
            secret: data_encoding::HEXLOWER.encode(ticket.secret.as_bytes()),
        }
    }
}

/// Why a text is not a ticket.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct InvalidTicket(String);

impl Ticket {
    /// The ticket `issuer` issues with `secret`, which reaches it at its addresses and through
    /// `relayed`.
    ///
    /// None when the issuer declares no address and `relayed` is none: a node that held the
    /// ticket could never reach the issuer.
    pub fn of(issuer: &Member, relayed: Option<Relayed>, secret: TicketSecret) -> Option<Self> {
        if issuer.addresses.is_empty() && relayed.is_none() {
            return None;
        }
        Some(Self {
            endpoint: issuer.endpoint.clone(),
            addresses: issuer.addresses.clone(),
            relayed,
            identity: ContentHash::of(issuer.identity_key.as_str().as_bytes()),
            secret,
        })
    }

    /// What the issuer's end of a connection is addressed by.
    pub fn endpoint(&self) -> &EndpointId {
        &self.endpoint
    }

    /// Where the issuer can be dialed directly.
    pub fn addresses(&self) -> &Addresses {
        &self.addresses
    }

    /// The Space's relays through which the issuer can be reached, and the pass for them; none
    /// when the Space ran no relay as the ticket was issued.
    pub fn relayed(&self) -> Option<&Relayed> {
        self.relayed.as_ref()
    }

    /// The secret to present to the issuer.
    pub fn secret(&self) -> &TicketSecret {
        &self.secret
    }

    /// Whether `key` is the issuer's identity key, which the ticket pins by hash.
    pub fn names(&self, key: &IdentityKey) -> bool {
        self.identity == ContentHash::of(key.as_str().as_bytes())
    }
}

impl fmt::Debug for Ticket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Ticket")
            .field("endpoint", &self.endpoint)
            .field("addresses", &self.addresses)
            .field("relayed", &self.relayed)
            .field("identity", &self.identity)
            .finish_non_exhaustive()
    }
}

impl fmt::Display for Ticket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let carried = Carried::from(self);
        // The fields are fixed text forms, so serializing them cannot fail.
        let json = serde_json::to_string(&carried).map_err(|_| fmt::Error)?;
        write!(f, "{PREFIX}{}", BASE64URL_NOPAD.encode(json.as_bytes()))
    }
}

impl std::str::FromStr for Ticket {
    type Err = InvalidTicket;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let encoded = text
            .strip_prefix(PREFIX)
            .ok_or_else(|| InvalidTicket("the text does not begin with `enco-ticket:`".into()))?;
        let json = BASE64URL_NOPAD
            .decode(encoded.as_bytes())
            .map_err(|error| InvalidTicket(error.to_string()))?;
        let carried: Carried =
            serde_json::from_slice(&json).map_err(|error| InvalidTicket(error.to_string()))?;
        Ticket::try_from(carried)
    }
}

impl Serialize for Ticket {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

#[cfg(test)]
mod tests;
