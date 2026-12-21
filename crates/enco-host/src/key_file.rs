//! A node's private key files: each keeps one key as text, readable by this user alone, and is
//! created once and never replaced.
//!
//! What the text of a key is, and which public half its member record must name, belong to
//! whoever keeps the key here.
use std::{
    fs::{DirBuilder, File, OpenOptions},
    io::{ErrorKind, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

/// A key file is missing, cannot be read or created, or is not this node's.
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
    /// The key file holds another key than the one this node's member record names.
    #[error("the key file {} does not belong to this node's member record", path.display())]
    Mismatch {
        /// The key file.
        path: PathBuf,
    },
}

/// The key kept at `path`, created as the text `generate` gives when no file is there; `parse`
/// reads a key from its text.
///
/// A new file is readable by this user alone and appears whole or not at all; a directory this
/// creates for it only this user can enter. A file already there is used as it is and never
/// replaced, so this can run again after a crash. Calls for one key come one at a time: two
/// that both find no file would each create one.
pub fn ensure<K>(
    path: &Path,
    generate: impl FnOnce() -> Result<String, String>,
    parse: impl FnOnce(&str) -> Result<K, String>,
) -> Result<K, KeyError> {
    let text = match read(path)? {
        Some(text) => text,
        None => {
            let uncreatable = |reason: String| KeyError::Uncreatable {
                path: path.to_owned(),
                reason,
            };
            let text = generate().map_err(uncreatable)?;
            create(path, &text).map_err(|error| uncreatable(error.to_string()))?;
            text
        }
    };
    parsed(path, &text, parse)
}

/// The key kept at `path`, which `parse` reads from its text; fails when no file is there.
pub fn open<K>(path: &Path, parse: impl FnOnce(&str) -> Result<K, String>) -> Result<K, KeyError> {
    let text = read(path)?.ok_or_else(|| KeyError::Missing {
        path: path.to_owned(),
    })?;
    parsed(path, &text, parse)
}

fn parsed<K>(
    path: &Path,
    text: &str,
    parse: impl FnOnce(&str) -> Result<K, String>,
) -> Result<K, KeyError> {
    parse(text).map_err(|reason| KeyError::Unreadable {
        path: path.to_owned(),
        reason,
    })
}

/// The text kept at `path`, without the line end that closes it; none when no file is there.
fn read(path: &Path) -> Result<Option<String>, KeyError> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text.trim_end().to_owned())),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(KeyError::Unreadable {
            path: path.to_owned(),
            reason: error.to_string(),
        }),
    }
}

/// Write `text` as the file at `path`, for this user alone, in a directory only this user can
/// enter when this creates it.
fn create(path: &Path, text: &str) -> std::io::Result<()> {
    let directory = path.parent().unwrap_or(Path::new("."));
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(directory)?;
    // Written beside the key file and renamed into place, so a crash leaves no partial key.
    let mut partial = path.as_os_str().to_owned();
    partial.push(".partial");
    let partial = PathBuf::from(partial);
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&partial)?;
    file.write_all(format!("{text}\n").as_bytes())?;
    file.sync_all()?;
    std::fs::rename(&partial, path)?;
    File::open(directory)?.sync_all()
}
