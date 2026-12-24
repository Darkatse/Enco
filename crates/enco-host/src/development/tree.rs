//! A directory in the home as an exact value: file bytes by canonical relative path.
//!
//! A source directory honors only the `.gitignore` files inside it, so its manifest hashes
//! equally on every machine. A write to it keeps ignored entries and `.git`, and is refused when
//! one of them is in the way, or when the write changes a `.gitignore` while ignored entries
//! exist. A directory Enco owns entirely, such as `sdk/`, is written whole.
mod read;
mod write;
use super::error::{EntryError, EntryProblem, HostFault};
use crate::store::{Manifest, SourcePath};
use enco_core::ContentHash;
use enco_kernel::{Store, StoreError};
pub(super) use read::{Directory, Ownership};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};
pub use write::WriteConflict;
pub(super) use write::{Effect, WritePlan};

/// Exact file bytes read from or to be written into a directory in the home, keyed by canonical
/// relative path.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct FileTree {
    pub(super) files: BTreeMap<SourcePath, Vec<u8>>,
}

impl FileTree {
    /// The tree of files Enco itself gives; a path that is not canonical and relative is its fault.
    pub(super) fn from_files<'a>(
        files: impl IntoIterator<Item = (&'a str, Vec<u8>)>,
    ) -> Result<Self, HostFault> {
        Ok(Self {
            files: files
                .into_iter()
                .map(|(path, bytes)| Ok((path.parse()?, bytes)))
                .collect::<Result<_, HostFault>>()?,
        })
    }

    /// Read source files using only ignore rules owned by this directory.
    pub async fn read(root: &Path) -> Result<Self, EntryError> {
        Ok(Directory::read(root, Ownership::Source).await?.value)
    }

    /// The manifest of this tree: each file's canonical path with the address of its bytes.
    pub fn manifest(&self) -> Manifest {
        self.files
            .iter()
            .map(|(path, bytes)| (path.clone(), ContentHash::of(bytes)))
            .collect()
    }

    /// The address the store registers this tree under: that of its manifest.
    pub fn hash(&self) -> ContentHash {
        self.manifest().hash()
    }

    /// Persist each file and the tree's manifest before offering its address to the registry.
    pub(super) async fn store(&self, store: &dyn Store) -> Result<ContentHash, StoreError> {
        for bytes in self.files.values() {
            store.put_blob(bytes).await?;
        }
        store.put_blob(&self.manifest().encode()).await
    }

    /// Write this tree to `root`, where nothing may be yet, adding each path written to
    /// `written`; false when something is there, and then nothing is written.
    pub(super) async fn create(
        self,
        root: &Path,
        written: &mut Vec<PathBuf>,
    ) -> Result<bool, EntryError> {
        let directory = Directory::read(root, Ownership::Source).await?;
        if directory.exists() {
            return Ok(false);
        }
        directory.plan_write(self).execute(written).await?;
        Ok(true)
    }

    /// Write this tree to `root`, a directory Enco owns whole: nothing else stays there.
    pub(super) async fn project(&self, root: &Path) -> Result<(), EntryError> {
        let directory = Directory::read(root, Ownership::Complete).await?;
        let plan = directory.plan_write(self.clone());
        plan.execute(&mut Vec::new()).await
    }
}

fn entry(path: &Path, problem: EntryProblem) -> EntryError {
    super::error::entry(path, problem)
}

#[cfg(test)]
#[path = "tree_tests.rs"]
mod tests;
