//! What the link reads of another member's record: where to dial it, and the keys its end of a
//! connection is addressed and admitted by.
use crate::{
    endpoint,
    identity::IdentityPublic,
    proof::{Claim, Exported},
};
use enco_core::{Addresses, Member, NodeId};
use iroh::PublicKey;

/// Another member, as the link reads its record.
#[derive(Debug)]
pub(crate) struct Record {
    /// The member's identity.
    pub(crate) node: NodeId,
    /// What the member's end of a connection is addressed by.
    pub(crate) endpoint: PublicKey,
    /// Where the member can be dialed.
    pub(crate) addresses: Addresses,
    identity: IdentityPublic,
}

/// A member record names a key that is not the text of one.
#[derive(Debug, thiserror::Error)]
pub(crate) enum InvalidRecord {
    /// The identity key is not the text of an ML-DSA-87 public key.
    #[error("its identity key is unreadable: {0}")]
    IdentityKey(String),
    /// The endpoint is not the text of an endpoint's public key.
    #[error("its endpoint is unreadable: {0}")]
    Endpoint(String),
}

impl Record {
    /// What `member`'s record says to the link.
    pub(crate) fn read(member: &Member) -> Result<Self, InvalidRecord> {
        Ok(Self {
            node: member.node,
            endpoint: endpoint::parse_id(&member.endpoint).map_err(InvalidRecord::Endpoint)?,
            addresses: member.addresses.clone(),
            identity: IdentityPublic::parse(&member.identity_key)
                .map_err(InvalidRecord::IdentityKey)?,
        })
    }

    /// Whether `claim` proves that this member holds the other end of a connection.
    ///
    /// `remote` is the key that end is addressed by, and `exported` the value the connection
    /// exported. The claim must name this member, the end must be addressed by the key the
    /// record names, and the claim must be signed with the identity key the record names.
    pub(crate) fn admits(&self, remote: PublicKey, exported: &Exported, claim: &Claim) -> bool {
        claim.node == self.node && self.endpoint == remote && claim.proves(&self.identity, exported)
    }
}
