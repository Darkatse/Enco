//! Registered content by its address, read only when its bytes are wanted.
//!
//! What the Space registered may have been registered on another node, so anything this node
//! lacks of it is asked of the other members and kept once obtained; a read fails with
//! [`ContentFailure::Missing`] when no member gave it, which names each member this node did
//! not reach. Whether such a member is waited for is the reader's to say: a comparison or a
//! rewind is one query and does not wait. What a node registered of its own intent is held by
//! that node alone, so it is read here and asked of no one.
use super::{ContentFailure, Development};
use crate::store::Manifest;
use enco_core::{ContentHash, Instructions, RegistrationRef};
use enco_kernel::{FetchError, FetchWait, Store, StoreError, Unobtained};

/// Why registered content could not be read from the store.
pub(super) enum StoredError {
    /// No member gave the bytes, or the stored manifest cannot be read back.
    Content(ContentFailure),
    /// This node's own store failed.
    Store(StoreError),
}

impl From<StoreError> for StoredError {
    fn from(error: StoreError) -> Self {
        match error {
            StoreError::Blob(hash) => Self::Content(ContentFailure::Missing {
                hash,
                unreached: Vec::new(),
            }),
            error => Self::Store(error),
        }
    }
}

impl From<FetchError> for StoredError {
    fn from(error: FetchError) -> Self {
        match error {
            FetchError::Unobtained(Unobtained {
                hash, unreached, ..
            }) => Self::Content(ContentFailure::Missing { hash, unreached }),
            FetchError::Store(error) => Self::from(error),
        }
    }
}

/// What a unit that is one file holds, known by its address before any stored bytes are read.
pub(super) enum FileContent {
    /// Bytes in hand: read from the home, or text a registration carries in itself.
    Held(Vec<u8>),
    /// The original that `registration` holds under `source`, not read yet.
    Stored {
        registration: RegistrationRef,
        source: ContentHash,
    },
}

impl FileContent {
    /// An instructions file, as the bytes its text is written in.
    pub(super) fn instructions(text: &Instructions) -> Self {
        Self::Held(text.as_str().as_bytes().to_vec())
    }

    /// The address of the bytes; nothing stored is read for it.
    pub(super) fn hash(&self) -> ContentHash {
        match self {
            Self::Held(bytes) => ContentHash::of(bytes),
            Self::Stored { source, .. } => *source,
        }
    }
}

/// The manifest that `bytes`, read under the address `source`, encode.
///
/// When they are no manifest, wherever they were read from, fails with the reason that the
/// caller reports as corrupt content.
pub(super) fn manifest(source: ContentHash, bytes: &[u8]) -> Result<Manifest, String> {
    Manifest::decode(bytes).map_err(|error| format!("manifest {source}: {error}"))
}

impl Development {
    /// The manifest of the source tree the Space registered under `source`; the files it lists
    /// are not read.
    ///
    /// `wait` says whether a member this node does not reach is waited for, here and in the
    /// two reads below.
    pub(super) async fn stored_manifest(
        &self,
        source: ContentHash,
        wait: FetchWait,
    ) -> Result<Manifest, StoredError> {
        let bytes = self.store.fetch_blob(&source, wait).await?;
        manifest(source, &bytes)
            .map_err(|reason| StoredError::Content(ContentFailure::Corrupt { reason }))
    }

    /// One file of a source tree the Space registered, by the address its manifest lists.
    pub(super) async fn stored_file(
        &self,
        hash: ContentHash,
        wait: FetchWait,
    ) -> Result<Vec<u8>, StoredError> {
        Ok(self.store.fetch_blob(&hash, wait).await?)
    }

    /// The original of `config.toml` that `registration` holds under `source`.
    pub(super) async fn stored_original(
        &self,
        registration: &RegistrationRef,
        source: ContentHash,
        wait: FetchWait,
    ) -> Result<Vec<u8>, StoredError> {
        Ok(match registration {
            RegistrationRef::Space(_) => self.store.fetch_blob(&source, wait).await?,
            RegistrationRef::Node(_) => self.store.get_blob(&source).await?,
        })
    }

    /// The bytes `content` stands for: those in hand, or the original read from the store.
    pub(super) async fn content_bytes(
        &self,
        content: FileContent,
        wait: FetchWait,
    ) -> Result<Vec<u8>, StoredError> {
        match content {
            FileContent::Held(bytes) => Ok(bytes),
            FileContent::Stored {
                registration,
                source,
            } => self.stored_original(&registration, source, wait).await,
        }
    }
}
