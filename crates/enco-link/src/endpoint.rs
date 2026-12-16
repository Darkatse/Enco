//! The key a member's end of a connection is addressed by: iroh's Ed25519 key, each half written
//! as lowercase hexadecimal text, as iroh writes the public one.
//!
//! It says where a connection goes. Who is on its other end is what the identity key proves.
use data_encoding::HEXLOWER;
use enco_core::EndpointId;
use iroh::{PublicKey, SecretKey};

/// A new secret half, as the text its key file keeps.
pub(crate) fn generate() -> String {
    HEXLOWER.encode(&SecretKey::generate().to_bytes())
}

/// The secret half that `text`, the content of a key file, keeps.
pub(crate) fn parse_secret(text: &str) -> Result<SecretKey, String> {
    let bytes = HEXLOWER
        .decode(text.as_bytes())
        .map_err(|error| error.to_string())?;
    let bytes: [u8; 32] = bytes
        .try_into()
        .map_err(|bytes: Vec<u8>| format!("the key is {} bytes long, not 32", bytes.len()))?;
    Ok(SecretKey::from_bytes(&bytes))
}

/// The public half of `secret`, as a member record carries it.
pub(crate) fn id(secret: &SecretKey) -> EndpointId {
    EndpointId::new(HEXLOWER.encode(secret.public().as_bytes()))
}

/// The public half that `id` writes; fails when it is not the text of one.
pub(crate) fn parse_id(id: &EndpointId) -> Result<PublicKey, String> {
    let bytes = HEXLOWER
        .decode(id.as_str().as_bytes())
        .map_err(|error| error.to_string())?;
    PublicKey::try_from(bytes.as_slice()).map_err(|error| error.to_string())
}
