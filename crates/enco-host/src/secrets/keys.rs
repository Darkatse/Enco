//! This node's key pair for receiving secrets: the private half in a key file, the public half
//! in the node's member record.
use crate::key_file::{self, KeyError};
use age::{pq::Identity, secrecy::ExposeSecret};
use enco_core::SealingKey;
use std::path::Path;

/// The sealing key of the key pair kept at `path`, creating the pair when no file is there.
///
/// The file is created as [`key_file::ensure`] creates one: a file already there is used as it
/// is and never replaced, so this can run again after a crash.
pub fn ensure_key_pair(path: &Path) -> Result<SealingKey, KeyError> {
    let generate = || Ok(Identity::generate().to_string().expose_secret().to_owned());
    Ok(sealing_key(&key_file::ensure(path, generate, parse)?))
}

/// The private key kept at `path`, which must belong to the pair whose public half is `public`.
pub(super) fn identity(path: &Path, public: &SealingKey) -> Result<Identity, KeyError> {
    let identity = key_file::open(path, parse)?;
    if sealing_key(&identity) != *public {
        return Err(KeyError::Mismatch {
            path: path.to_owned(),
        });
    }
    Ok(identity)
}

fn parse(text: &str) -> Result<Identity, String> {
    text.parse().map_err(|error: &str| error.to_owned())
}

/// The public half of `identity`, as a member record carries it.
fn sealing_key(identity: &Identity) -> SealingKey {
    SealingKey::new(identity.to_public().to_string())
}
