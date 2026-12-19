//! A source tree as the store keeps it: a manifest blob mapping each canonical relative file path
//! to the address of its bytes.
//!
//! A tree has one manifest and a manifest has one byte form, so the address of those bytes is the
//! address of the tree. Encoding, decoding and path canonicality live here once: admission and
//! readers accept the same bytes and refuse every other. Reading or writing directory files on
//! disk belongs to `development`.
use enco_core::ContentHash;
use serde::{Deserialize, Serialize};
use std::{
    borrow::Borrow,
    collections::{BTreeMap, BTreeSet},
    fmt,
    path::{Component, Path},
    str::FromStr,
};

/// A canonical UTF-8 path relative to a file tree, with `/` as its separator.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(transparent)]
pub struct SourcePath(String);

/// Text that is not a [`SourcePath`]: an empty, `.` or `..` part, a `\\`, or an absolute path.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("source path must be a normalized relative path: {0}")]
pub struct InvalidSourcePath(String);

impl FromStr for SourcePath {
    type Err = InvalidSourcePath;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if text
            .split('/')
            .any(|part| part.is_empty() || matches!(part, "." | ".."))
            || text.contains('\\')
            || Path::new(text)
                .components()
                .any(|part| !matches!(part, Component::Normal(_)))
        {
            return Err(InvalidSourcePath(text.into()));
        }
        Ok(Self(text.into()))
    }
}

impl SourcePath {
    /// The path as text, with `/` between its parts.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Borrow<str> for SourcePath {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl AsRef<Path> for SourcePath {
    fn as_ref(&self) -> &Path {
        Path::new(&self.0)
    }
}

impl fmt::Display for SourcePath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl<'de> Deserialize<'de> for SourcePath {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?
            .parse()
            .map_err(serde::de::Error::custom)
    }
}

/// Bytes that are not an encoded [`Manifest`].
#[derive(Debug, thiserror::Error)]
pub enum InvalidManifest {
    /// Not a JSON object that maps canonical paths to content addresses.
    #[error(transparent)]
    Malformed(#[from] serde_json::Error),
    /// A manifest written in other bytes than [`Manifest::encode`] gives it, whose address would
    /// therefore not be the tree's.
    #[error("manifest is not in its canonical bytes")]
    NotCanonical,
}

/// A stored source tree: each file's canonical relative path and the address of its bytes.
///
/// A tree's registered address is [`Manifest::hash`], the address of its only byte form: a compact
/// JSON object with one key per file in UTF-8 byte order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Manifest(BTreeMap<SourcePath, ContentHash>);

/// A path given twice keeps the address given last.
impl FromIterator<(SourcePath, ContentHash)> for Manifest {
    fn from_iter<I: IntoIterator<Item = (SourcePath, ContentHash)>>(files: I) -> Self {
        Self(files.into_iter().collect())
    }
}

impl Manifest {
    /// The manifest `bytes` encode.
    ///
    /// Fails unless they are exactly what [`Manifest::encode`] gives for it, so the address of
    /// the bytes read is the [`Manifest::hash`] of what they decode to.
    pub fn decode(bytes: &[u8]) -> Result<Self, InvalidManifest> {
        let manifest = Self(serde_json::from_slice(bytes)?);
        if manifest.encode() == bytes {
            Ok(manifest)
        } else {
            Err(InvalidManifest::NotCanonical)
        }
    }

    /// The only byte form of this manifest, whose [`ContentHash`] addresses the tree.
    pub fn encode(&self) -> Vec<u8> {
        let object = self
            .0
            .iter()
            .map(|(path, hash)| {
                (
                    path.as_str().to_owned(),
                    serde_json::Value::String(hash.to_string()),
                )
            })
            .collect();
        serde_json::Value::Object(object).to_string().into_bytes()
    }

    /// Content address of the encoded manifest, which registers the tree as a whole.
    pub fn hash(&self) -> ContentHash {
        ContentHash::of(&self.encode())
    }

    /// Every file in the tree, ordered by canonical path.
    pub fn files(&self) -> &BTreeMap<SourcePath, ContentHash> {
        &self.0
    }

    /// Consume the manifest into its path-to-address map.
    pub fn into_files(self) -> BTreeMap<SourcePath, ContentHash> {
        self.0
    }

    /// The file address recorded at `path`, when the tree holds that path.
    pub fn get(&self, path: &SourcePath) -> Option<ContentHash> {
        self.0.get(path).copied()
    }

    /// The address of each file, in path order; it repeats when several files hold the same bytes.
    pub fn addresses(&self) -> impl Iterator<Item = ContentHash> + '_ {
        self.0.values().copied()
    }

    /// Paths whose presence or file address differs between this manifest and `other`.
    pub fn changes<'a>(&'a self, other: &'a Self) -> BTreeSet<&'a SourcePath> {
        self.0
            .keys()
            .chain(other.0.keys())
            .filter(|path| self.0.get(*path) != other.0.get(*path))
            .collect()
    }
}
