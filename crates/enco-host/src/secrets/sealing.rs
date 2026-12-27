//! Sealing a value to full nodes, and opening it with this node's private key.
//!
//! A sealed value is an armored age file: text, which the control plane's log carries as it is.
//! Sealing is randomized, so one value sealed twice gives two different texts.
use crate::store::SecretRecipient;
use age::{
    Decryptor, Encryptor, Recipient,
    armor::{ArmoredReader, ArmoredWriter, Format},
    pq,
};
use enco_core::{NodeId, Sealed};
use enco_kernel::SecretValue;
use std::{
    collections::BTreeMap,
    io::{Read, Write},
};

/// Why a value could not be sealed.
#[derive(Debug, thiserror::Error)]
pub enum SealError {
    /// A node's sealing key is not a key this store seals with.
    #[error("the sealing key of node {node} is invalid: {reason}")]
    Key {
        /// Whose key it is.
        node: NodeId,
        /// What is wrong with it.
        reason: &'static str,
    },
    /// Sealing to the keys failed.
    #[error("{0}")]
    Sealing(String),
}

/// The full nodes values are sealed to, with the sealing key of each read.
pub(super) struct Recipients(BTreeMap<NodeId, pq::Recipient>);

impl Recipients {
    /// `nodes` as the recipients of sealed values.
    ///
    /// A node given twice is one recipient, under the key given last. Fails when the sealing key
    /// of one of them is not a key this store seals with.
    pub(super) fn of<'a>(
        nodes: impl IntoIterator<Item = &'a SecretRecipient>,
    ) -> Result<Self, SealError> {
        let mut recipients = BTreeMap::new();
        for SecretRecipient {
            node, sealing_key, ..
        } in nodes
        {
            let key = sealing_key.as_str().parse::<pq::Recipient>();
            let key = key.map_err(|reason| SealError::Key {
                node: *node,
                reason,
            })?;
            recipients.insert(*node, key);
        }
        Ok(Self(recipients))
    }

    /// `value` sealed so that each of these nodes, and no other, can open it.
    pub(super) fn seal(&self, value: &SecretValue) -> Result<Sealed, SealError> {
        let sealing = |error: &dyn std::error::Error| SealError::Sealing(error.to_string());
        let recipients = self.0.values().map(|key| key as &dyn Recipient);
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
        let ciphertext = String::from_utf8(armored).map_err(|error| sealing(&error))?;
        Ok(Sealed {
            to: self.0.keys().copied().collect(),
            ciphertext,
        })
    }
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
