//! This node's key pair for receiving secrets: the private half in one file that only this user
//! can read, the public half in the node's member record.
use age::{pq::Identity, secrecy::ExposeSecret};
use enco_core::SealingKey;
use std::{
    fs::{DirBuilder, File, OpenOptions},
    io::{ErrorKind, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

/// The key file is missing, cannot be read or created, or is not this node's.
#[derive(Debug, thiserror::Error)]
pub enum KeyError {
    /// No key file exists; it is created once, when the node founds its Space.
    #[error("the key file {} is missing", path.display())]
    Missing {
        /// Where the key file belongs.
        path: PathBuf,
    },
    /// The key file could not be read, or holds no private key.
    #[error("cannot read the key file {}: {reason}", path.display())]
    Unreadable {
        /// The key file.
        path: PathBuf,
        /// What failed.
        reason: String,
    },
    /// The key file could not be created.
    #[error("cannot create the key file {}: {reason}", path.display())]
    Uncreatable {
        /// Where the key file belongs.
        path: PathBuf,
        /// What failed.
        reason: String,
    },
    /// The key file holds another key pair than the one this node's member record names.
    #[error("the key file {} does not belong to this node's member record", path.display())]
    Mismatch {
        /// The key file.
        path: PathBuf,
    },
}

/// The sealing key of the key pair kept at `path`, creating the pair when no file is there.
///
/// A new file is readable by this user alone and appears whole or not at all; a directory this
/// creates for it only this user can enter. A file already there is used as it is and never
/// replaced, so this can run again after a crash.
pub fn ensure_key_pair(path: &Path) -> Result<SealingKey, KeyError> {
    if let Some(identity) = read(path)? {
        return Ok(sealing_key(&identity));
    }
    let uncreatable = |error: std::io::Error| KeyError::Uncreatable {
        path: path.to_owned(),
        reason: error.to_string(),
    };
    let directory = path.parent().unwrap_or(Path::new("."));
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(directory)
        .map_err(uncreatable)?;
    let identity = Identity::generate();
    let text = format!("{}\n", identity.to_string().expose_secret());
    // Written beside the key file and renamed into place, so a crash leaves no partial key.
    let mut partial = path.as_os_str().to_owned();
    partial.push(".partial");
    let partial = PathBuf::from(partial);
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&partial)
        .map_err(uncreatable)?;
    file.write_all(text.as_bytes())
        .and_then(|()| file.sync_all())
        .and_then(|()| std::fs::rename(&partial, path))
        .and_then(|()| File::open(directory)?.sync_all())
        .map_err(uncreatable)?;
    Ok(sealing_key(&identity))
}

/// The private key kept at `path`, which must belong to the pair whose public half is `public`.
pub(super) fn identity(path: &Path, public: &SealingKey) -> Result<Identity, KeyError> {
    let identity = read(path)?.ok_or_else(|| KeyError::Missing {
        path: path.to_owned(),
    })?;
    if sealing_key(&identity) != *public {
        return Err(KeyError::Mismatch {
            path: path.to_owned(),
        });
    }
    Ok(identity)
}

/// The private key kept at `path`; none when no file is there.
fn read(path: &Path) -> Result<Option<Identity>, KeyError> {
    let unreadable = |reason: String| KeyError::Unreadable {
        path: path.to_owned(),
        reason,
    };
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(unreadable(error.to_string())),
    };
    let identity = text
        .trim_end()
        .parse()
        .map_err(|error: &str| unreadable(error.into()))?;
    Ok(Some(identity))
}

/// The public half of `identity`, as a member record carries it.
fn sealing_key(identity: &Identity) -> SealingKey {
    SealingKey::new(identity.to_public().to_string())
}
