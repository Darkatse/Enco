//! Registered content by its address, read only when its bytes are wanted.
//!
//! What the Space registered may have been registered on another node, so anything this node
//! lacks of it is asked of the other members and kept once obtained; a read fails with
//! [`enco_kernel::StoreError::BlobUnobtained`] when no member gave it, which names each member
//! this node did not reach. Whether such a member is waited for is the reader's to say: a
//! comparison or a rewind is one query and does not wait. What a node registered of its own
//! intent is held by that node alone, so it is read here and asked of no one.
use super::{Development, DevelopmentError};
use crate::store::Manifest;
use enco_core::{ContentHash, Instructions, RegistrationRef};
use enco_kernel::{FetchWait, Store};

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
/// Fails with [`DevelopmentError::Corrupt`] when they are no manifest, wherever they were read
/// from.
pub(super) fn manifest(source: ContentHash, bytes: &[u8]) -> Result<Manifest, DevelopmentError> {
    Manifest::decode(bytes)
        .map_err(|error| DevelopmentError::Corrupt(format!("manifest {source}: {error}")))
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
    ) -> Result<Manifest, DevelopmentError> {
        manifest(source, &self.store.fetch_blob(&source, wait).await?)
    }

    /// One file of a source tree the Space registered, by the address its manifest lists.
    pub(super) async fn stored_file(
        &self,
        hash: ContentHash,
        wait: FetchWait,
    ) -> Result<Vec<u8>, DevelopmentError> {
        Ok(self.store.fetch_blob(&hash, wait).await?)
    }

    /// The original of `config.toml` that `registration` holds under `source`.
    pub(super) async fn stored_original(
        &self,
        registration: &RegistrationRef,
        source: ContentHash,
        wait: FetchWait,
    ) -> Result<Vec<u8>, DevelopmentError> {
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
    ) -> Result<Vec<u8>, DevelopmentError> {
        match content {
            FileContent::Held(bytes) => Ok(bytes),
            FileContent::Stored {
                registration,
                source,
            } => self.stored_original(&registration, source, wait).await,
        }
    }
}
