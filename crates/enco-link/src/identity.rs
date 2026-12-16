//! The identity key a member proves itself with: an ML-DSA-87 key pair, each half written as
//! text that begins with the algorithm's name.
use aws_lc_rs::{
    error::Unspecified,
    signature::{KeyPair as _, ML_DSA_87, ML_DSA_87_SIGNING, PqdsaKeyPair, UnparsedPublicKey},
};
use data_encoding::BASE64;
use enco_core::IdentityKey;

/// What the text of either half begins with. A key of another algorithm begins otherwise, and
/// is refused as unreadable.
const TAG: &str = "ml-dsa-87:";

/// A node's identity key pair.
#[derive(Debug)]
pub(crate) struct IdentityPair(PqdsaKeyPair);

impl IdentityPair {
    /// A new pair, as the text its key file keeps.
    pub(crate) fn generate() -> Result<String, String> {
        let pair = PqdsaKeyPair::generate(&ML_DSA_87_SIGNING).map_err(|error| error.to_string())?;
        let document = pair.to_pkcs8v1().map_err(|error| error.to_string())?;
        Ok(tagged(document.as_ref()))
    }

    /// The pair that `text`, the content of a key file, keeps.
    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        PqdsaKeyPair::from_pkcs8(&ML_DSA_87_SIGNING, &untagged(text)?)
            .map(Self)
            .map_err(|error| error.to_string())
    }

    /// The public half, as a member record carries it.
    pub(crate) fn public(&self) -> IdentityKey {
        IdentityKey::new(tagged(self.0.public_key().as_ref()))
    }

    /// The signature of `message`, which is [`signature_len`] bytes long.
    pub(crate) fn sign(&self, message: &[u8]) -> Result<Vec<u8>, Unspecified> {
        let mut signature = vec![0; signature_len()];
        let written = self.0.sign(message, &mut signature)?;
        signature.truncate(written);
        Ok(signature)
    }
}

/// The length in bytes of every signature an identity key makes.
pub(crate) fn signature_len() -> usize {
    ML_DSA_87_SIGNING.signature_len()
}

/// The public half of a member's identity key pair, read from its record.
#[derive(Debug)]
pub(crate) struct IdentityPublic(Vec<u8>);

impl IdentityPublic {
    /// The key that `key` writes; fails when it is not the text of an ML-DSA-87 public key.
    pub(crate) fn parse(key: &IdentityKey) -> Result<Self, String> {
        let bytes = untagged(key.as_str())?;
        let expected = ML_DSA_87_SIGNING.public_key_len();
        if bytes.len() != expected {
            return Err(format!(
                "the key is {} bytes long, not {expected}",
                bytes.len()
            ));
        }
        Ok(Self(bytes))
    }

    /// Whether `signature` is this key's signature of `message`.
    pub(crate) fn verifies(&self, message: &[u8], signature: &[u8]) -> bool {
        UnparsedPublicKey::new(&ML_DSA_87, &self.0)
            .verify(message, signature)
            .is_ok()
    }
}

fn tagged(bytes: &[u8]) -> String {
    format!("{TAG}{}", BASE64.encode(bytes))
}

fn untagged(text: &str) -> Result<Vec<u8>, String> {
    let encoded = text
        .strip_prefix(TAG)
        .ok_or_else(|| format!("the key does not begin with {TAG}"))?;
    BASE64
        .decode(encoded.as_bytes())
        .map_err(|error| error.to_string())
}
