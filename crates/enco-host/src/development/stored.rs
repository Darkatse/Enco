//! What a registration of the Space stored, read back by its address: a plugin's source tree,
//! or the original of `config.toml`.
//!
//! Another node may have registered it, and this node then holds none of it. What the node
//! lacks it asks of the other nodes as it reads, and keeps; a read fails with
//! [`enco_kernel::StoreError::BlobUnobtained`] when no node gave it.
use super::{
    Development, DevelopmentError,
    tree::{FileTree, SourcePath},
};
use enco_core::ContentHash;
use std::collections::BTreeMap;

impl Development {
    /// The files of the source tree a registration stored under `source`.
    pub(super) async fn stored_tree(
        &self,
        source: ContentHash,
    ) -> Result<FileTree, DevelopmentError> {
        let mut files = BTreeMap::new();
        for (path, hash) in self.stored_manifest(source).await? {
            files.insert(path, self.store.fetch_blob(hash).await?);
        }
        Ok(FileTree { files })
    }

    /// Each file of the source tree a registration stored under `source`, by its path, with
    /// the address of its bytes; the files themselves are not read.
    pub(super) async fn stored_manifest(
        &self,
        source: ContentHash,
    ) -> Result<BTreeMap<SourcePath, ContentHash>, DevelopmentError> {
        FileTree::listed(source, &self.store.fetch_blob(source).await?)
    }

    /// The original of `config.toml` that a registration stored under `source`.
    pub(super) async fn stored_original(
        &self,
        source: ContentHash,
    ) -> Result<Vec<u8>, DevelopmentError> {
        Ok(self.store.fetch_blob(source).await?)
    }
}
