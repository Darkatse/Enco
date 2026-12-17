//! What a member sends to prove, on one connection, which member it is.
//!
//! It signs the value that both ends of the connection derive from its TLS session and no one
//! else can, together with its own identity. A claim recorded on one connection is therefore
//! worth nothing on another, and neither end can pass the other's claim off as its own.
use crate::identity::{IdentityPair, IdentityPublic, signature_len};
use aws_lc_rs::error::Unspecified;
use enco_core::NodeId;

/// What both ends of one connection export from its TLS session under `label`.
pub(crate) struct Exported {
    /// What names the exported value in the TLS session, and opens every statement made in
    /// this exchange, so a claim is bound to the exchange it was made in.
    pub(crate) label: &'static [u8],
    /// The exported value itself.
    pub(crate) value: [u8; 32],
}

/// The length in bytes of a node's identity as a claim carries it: its text.
const NODE_BYTES: usize = 26;

/// One end's claim to be a member, made on one connection.
#[derive(Debug)]
pub(crate) struct Claim {
    /// The member the end claims to be.
    pub(crate) node: NodeId,
    signature: Vec<u8>,
}

impl Claim {
    /// The claim of `node`, which holds `identity`, on the connection that exported `exported`.
    pub(crate) fn make(
        identity: &IdentityPair,
        exported: &Exported,
        node: NodeId,
    ) -> Result<Self, Unspecified> {
        let signature = identity.sign(&statement(exported, node))?;
        Ok(Self { node, signature })
    }

    /// Whether the holder of `key` made this claim on the connection that exported `exported`.
    pub(crate) fn proves(&self, key: &IdentityPublic, exported: &Exported) -> bool {
        key.verifies(&statement(exported, self.node), &self.signature)
    }

    /// The length in bytes of every encoded claim.
    pub(crate) fn encoded_len() -> usize {
        NODE_BYTES + signature_len()
    }

    /// The claim as an exchange carries it: the node's identity as text, then the signature.
    pub(crate) fn encode(&self) -> Vec<u8> {
        [self.node.to_string().as_bytes(), &self.signature].concat()
    }

    /// The claim that `bytes` encode; none when they are not [`Claim::encoded_len`] bytes that
    /// begin with a node's identity.
    pub(crate) fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != Self::encoded_len() {
            return None;
        }
        let (node, signature) = bytes.split_at(NODE_BYTES);
        Some(Self {
            node: std::str::from_utf8(node).ok()?.parse().ok()?,
            signature: signature.to_vec(),
        })
    }
}

/// What `signer` signs to prove that it holds one end of the connection that exported
/// `exported`.
fn statement(exported: &Exported, signer: NodeId) -> Vec<u8> {
    [
        exported.label,
        &exported.value,
        signer.to_string().as_bytes(),
    ]
    .concat()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair() -> IdentityPair {
        IdentityPair::parse(&IdentityPair::generate().unwrap()).unwrap()
    }

    #[test]
    fn a_claim_proves_its_signer_on_its_own_connection_alone() {
        let (pair, node) = (pair(), NodeId::new());
        let key = IdentityPublic::parse(&pair.public()).unwrap();
        let one = Exported {
            label: b"label",
            value: [1; 32],
        };
        let other_connection = Exported {
            label: b"label",
            value: [2; 32],
        };
        let claim = Claim::make(&pair, &one, node).unwrap();
        assert!(claim.proves(&key, &one));
        // Recorded on one connection and sent on another, which exported another value.
        assert!(!claim.proves(&key, &other_connection));
        // Made in one exchange and sent in another, which exports under another label.
        let other_exchange = Exported {
            label: b"another label",
            value: [1; 32],
        };
        assert!(!claim.proves(&key, &other_exchange));
        // Passed off as the claim of another member.
        let borrowed = Claim {
            node: NodeId::new(),
            signature: claim.signature.clone(),
        };
        assert!(!borrowed.proves(&key, &one));
        // Checked against the key of another member.
        let other = IdentityPublic::parse(&self::pair().public()).unwrap();
        assert!(!claim.proves(&other, &one));
    }
}
