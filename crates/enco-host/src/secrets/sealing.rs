//! Sealing a value to members, and opening it with this node's private key.
//!
//! A sealed value is an armored age file: text, which the control plane's log carries as it is.
//! Sealing is randomized, so one value sealed twice gives two different texts.
use age::{
    Decryptor, Encryptor, Recipient,
    armor::{ArmoredReader, ArmoredWriter, Format},
    pq,
};
use enco_core::{Member, NodeId};
use enco_kernel::SecretValue;
use std::io::{Read, Write};

/// Why a value could not be sealed.
#[derive(Debug, thiserror::Error)]
pub enum SealError {
    /// A member's sealing key is not a key this store seals with.
    #[error("the sealing key of member {node} is invalid: {reason}")]
    Key {
        /// The member.
        node: NodeId,
        /// What is wrong with it.
        reason: &'static str,
    },
    /// Sealing to the keys failed.
    #[error("{0}")]
    Sealing(String),
}

/// `value` sealed so that each of `members`, and no other node, can open it.
pub(super) fn seal<'a>(
    value: &SecretValue,
    members: impl IntoIterator<Item = &'a Member>,
) -> Result<String, SealError> {
    let recipients = members
        .into_iter()
        .map(|member| {
            member
                .sealing_key
                .as_str()
                .parse::<pq::Recipient>()
                .map_err(|reason| SealError::Key {
                    node: member.node,
                    reason,
                })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let sealing = |error: &dyn std::error::Error| SealError::Sealing(error.to_string());
    let recipients = recipients
        .iter()
        .map(|recipient| recipient as &dyn Recipient);
    let encryptor = Encryptor::with_recipients(recipients).map_err(|error| sealing(&error))?;
    let mut armored = Vec::new();
    let output = ArmoredWriter::wrap_output(&mut armored, Format::AsciiArmor)
        .map_err(|error| sealing(&error))?;
    let mut writer = encryptor
        .wrap_output(output)
        .map_err(|error| sealing(&error))?;
    writer
        .write_all(value.expose().as_bytes())
        .and_then(|()| writer.finish())
        .and_then(|output| output.finish())
        .map_err(|error| sealing(&error))?;
    String::from_utf8(armored).map_err(|error| sealing(&error))
}

/// The value `ciphertext` holds, opened with `identity`; why it could not be opened otherwise.
pub(super) fn open(identity: &pq::Identity, ciphertext: &str) -> Result<SecretValue, String> {
    let mut plaintext = Vec::new();
    Decryptor::new_buffered(ArmoredReader::new(ciphertext.as_bytes()))
        .map_err(|error| error.to_string())?
        .decrypt(std::iter::once(identity as &dyn age::Identity))
        .map_err(|error| error.to_string())?
        .read_to_end(&mut plaintext)
        .map_err(|error| error.to_string())?;
    let value = String::from_utf8(plaintext).map_err(|error| error.to_string())?;
    SecretValue::new(value).map_err(|error| error.to_string())
}
