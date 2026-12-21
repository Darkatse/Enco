//! The pass a member signs into its tickets, which has the Space's relays let a ticket's holder
//! through until the ticket's first use is due.
//!
//! The pass names the member and when it expires, and the member signs both with its endpoint
//! key: a relay admits members by their endpoint keys already, so its admission stays on what
//! addresses an endpoint, and a member's identity is still proven on the connection it then
//! makes.
use chrono::{DateTime, Utc};
use data_encoding::BASE64URL_NOPAD;
use enco_core::NodeId;
use iroh::{PublicKey, SecretKey, Signature};
use std::collections::BTreeMap;

/// Domain separation prefix for relay join passes.
const PASS_TAG: &[u8] = b"enco relay join\0";

/// Length of a ULID node identity written as text.
const NODE_BYTES: usize = 26;

/// Length of the signed payload: tag (16) + node ID (26) + unix timestamp (8).
const PAYLOAD_LEN: usize = PASS_TAG.len() + NODE_BYTES + 8;

/// Total byte length of a decoded pass: payload + 64-byte Ed25519 signature.
const PASS_LEN: usize = PAYLOAD_LEN + Signature::LENGTH;

/// Sign a temporary relay pass for `node` valid until `expires_at`.
pub(crate) fn sign(node: NodeId, endpoint: &SecretKey, expires_at: DateTime<Utc>) -> String {
    let payload = payload(node, expires_at.timestamp());
    let signature = endpoint.sign(&payload);
    let mut bytes = Vec::with_capacity(PASS_LEN);
    bytes.extend_from_slice(&payload);
    bytes.extend_from_slice(&signature.to_bytes());
    BASE64URL_NOPAD.encode(&bytes)
}

/// Whether `token` is a pass a member among `members`, by their endpoint keys, signed and that
/// has not expired at `now`.
pub(crate) fn verify(
    token: &str,
    members: &BTreeMap<NodeId, PublicKey>,
    now: DateTime<Utc>,
) -> bool {
    signer(token, members, now).is_some()
}

fn signer(
    token: &str,
    members: &BTreeMap<NodeId, PublicKey>,
    now: DateTime<Utc>,
) -> Option<NodeId> {
    let bytes = BASE64URL_NOPAD.decode(token.as_bytes()).ok()?;
    if bytes.len() != PASS_LEN || !bytes.starts_with(PASS_TAG) {
        return None;
    }
    let (body, sig_bytes) = bytes.split_at(PAYLOAD_LEN);
    let node_str = std::str::from_utf8(&body[PASS_TAG.len()..PASS_TAG.len() + NODE_BYTES]).ok()?;
    let node: NodeId = node_str.parse().ok()?;
    let ts_bytes: [u8; 8] = body[PASS_TAG.len() + NODE_BYTES..].try_into().ok()?;
    let expires_at = i64::from_be_bytes(ts_bytes);
    if now.timestamp() >= expires_at {
        return None;
    }
    let key = members.get(&node)?;
    let sig_array: [u8; Signature::LENGTH] = sig_bytes.try_into().ok()?;
    let signature = Signature::from_bytes(&sig_array);
    key.verify(body, &signature).ok()?;
    Some(node)
}

fn payload(node: NodeId, expires_at: i64) -> [u8; PAYLOAD_LEN] {
    let mut out = [0u8; PAYLOAD_LEN];
    out[..PASS_TAG.len()].copy_from_slice(PASS_TAG);
    let id = node.to_string();
    out[PASS_TAG.len()..PASS_TAG.len() + NODE_BYTES].copy_from_slice(id.as_bytes());
    out[PASS_TAG.len() + NODE_BYTES..].copy_from_slice(&expires_at.to_be_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    #[test]
    fn a_pass_verifies_only_for_an_active_member_before_expiry() {
        let node = NodeId::new();
        let secret = SecretKey::generate();
        let now = Utc::now();
        let members = BTreeMap::from([(node, secret.public())]);

        let valid = sign(node, &secret, now + Duration::minutes(10));
        assert!(verify(&valid, &members, now));
        assert!(!verify(&valid, &members, now + Duration::minutes(11)));
        assert!(!verify(&valid, &BTreeMap::new(), now));
        assert!(!verify("not-a-pass", &members, now));
    }
}
