//! Planning a write to a directory before touching it, so a conflict stops the write before any
//! file changes.
//!
//! A plan is made from addresses alone: it needs the bytes of only the files that differ.
use super::{Directory, FileTree, Ownership, read::Excluded};
use crate::{
    development::error::{EntryError, io},
    store::{Manifest, SourcePath},
};
use enco_core::ContentHash;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};

/// What stands in the way of writing a directory.
///
/// A conflict is determined from the same directory observation as the planned writes.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WriteConflict {
    /// The file holds an edit that is not registered, which the write would overwrite.
    Unregistered {
        /// The edited file.
        path: PathBuf,
    },
    /// An ignored entry occupies a path the target writes.
    Occupied {
        /// The ignored entry.
        path: PathBuf,
    },
    /// An ignored entry keeps the directory from being removed.
    Ignored {
        /// The ignored entry.
        path: PathBuf,
    },
    /// The target's ignore rules differ, so this ignored entry could become source.
    IgnoreRulesChanged {
        /// The ignored entry.
        path: PathBuf,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::development) enum Effect {
    Unchanged,
    Written,
    Removed,
}

enum Operation {
    RemoveFile(PathBuf),
    RemoveDirectory(PathBuf),
    CreateDirectory(PathBuf),
    Write { path: PathBuf, bytes: Vec<u8> },
}

/// An executable file operation list. Constructing it never changes the directory.
pub(in crate::development) struct WritePlan {
    operations: Vec<Operation>,
    effect: Effect,
}

/// A write planned from addresses alone: every operation but the writes themselves, and the
/// files it still lacks the bytes of.
pub(in crate::development) struct PendingWrite {
    root: PathBuf,
    operations: Vec<Operation>,
    lacking: BTreeMap<SourcePath, ContentHash>,
}

impl Directory {
    /// Plan making this directory hold exactly the tree `target` lists, keeping excluded entries.
    ///
    /// Conflicts are found here, before any bytes are read; the plan lacks the bytes of the files
    /// whose address differs from what the directory holds, and of no other.
    pub fn plan_toward(self, target: &Manifest) -> Result<PendingWrite, Vec<WriteConflict>> {
        let target_paths = self.paths(target);
        let current = self.value.manifest();
        let rules_changed = target.changes(&current).into_iter().any(|path| {
            std::path::Path::new(path.as_str())
                .file_name()
                .is_some_and(|name| name == ".gitignore")
        });
        self.refuse(|path, excluded| {
            if target_paths
                .iter()
                .any(|target| target.starts_with(path) || path.starts_with(target))
            {
                Some(WriteConflict::Occupied { path: path.clone() })
            } else if rules_changed && matches!(excluded, Excluded::Ignored) {
                Some(WriteConflict::IgnoreRulesChanged { path: path.clone() })
            } else {
                None
            }
        })?;
        Ok(self.pending(target))
    }

    /// The write that makes this directory hold exactly the tree `target` lists, where nothing
    /// stands in the way.
    fn pending(self, target: &Manifest) -> PendingWrite {
        let current = self.value.manifest();
        let target_paths = self.paths(target);
        let mut operations = Vec::new();
        let mut directories = Vec::new();
        for (path, kind) in self.included() {
            if kind.is_dir() {
                let replaced = target_paths.iter().any(|target| path.starts_with(target));
                let unused = self.ownership == Ownership::Complete
                    && path != &self.root
                    && !target_paths.iter().any(|target| target.starts_with(path));
                if replaced || unused {
                    directories.push(path.clone());
                }
            } else if !kind.is_file() || !target_paths.contains(path) {
                operations.push(Operation::RemoveFile(path.clone()));
            }
        }
        operations.extend(deepest_first(directories));
        if self
            .entries
            .get(&self.root)
            .is_none_or(|kind| !kind.is_dir())
        {
            operations.push(Operation::CreateDirectory(self.root.clone()));
        }
        let lacking = target
            .files()
            .iter()
            .filter(|(path, hash)| current.get(path) != Some(**hash))
            .map(|(path, hash)| (path.clone(), *hash))
            .collect();
        PendingWrite {
            root: self.root,
            operations,
            lacking,
        }
    }

    /// Plan making this directory hold exactly `target`, whose bytes are all in hand.
    ///
    /// It is for a directory in which nothing is kept: one Enco owns whole, or one that is not
    /// there yet.
    pub(super) fn plan_write(self, target: FileTree) -> WritePlan {
        let mut pending = self.pending(&target.manifest());
        for (path, bytes) in target.files {
            if pending.lacking.contains_key(&path) {
                pending.operations.push(Operation::Write {
                    path: pending.root.join(path),
                    bytes,
                });
            }
        }
        WritePlan::new(pending.operations, Effect::Written)
    }

    /// Plan removing this directory; every excluded entry blocks it.
    pub fn plan_removal(self) -> Result<WritePlan, Vec<WriteConflict>> {
        self.refuse(|path, _| Some(WriteConflict::Ignored { path: path.clone() }))?;
        let mut operations = Vec::new();
        let mut directories = Vec::new();
        for (path, kind) in self.included() {
            if kind.is_dir() {
                directories.push(path.clone());
            } else {
                operations.push(Operation::RemoveFile(path.clone()));
            }
        }
        operations.extend(deepest_first(directories));
        Ok(WritePlan::new(operations, Effect::Removed))
    }

    /// Where the files of `target` belong in this directory.
    fn paths(&self, target: &Manifest) -> BTreeSet<PathBuf> {
        let files = target.files().keys();
        files.map(|path| self.root.join(path)).collect()
    }

    fn refuse(
        &self,
        conflict: impl Fn(&PathBuf, &Excluded) -> Option<WriteConflict>,
    ) -> Result<(), Vec<WriteConflict>> {
        let conflicts: Vec<_> = self
            .excluded
            .iter()
            .filter_map(|(path, excluded)| conflict(path, excluded))
            .collect();
        if conflicts.is_empty() {
            Ok(())
        } else {
            Err(conflicts)
        }
    }

    fn included(&self) -> impl Iterator<Item = (&PathBuf, &std::fs::FileType)> {
        self.entries
            .iter()
            .filter(|(path, _)| !self.excluded.contains_key(*path))
    }
}

impl PendingWrite {
    /// The finished plan, once `read` has given the bytes at the address of each file it lacks.
    pub async fn complete<E, R>(
        mut self,
        mut read: impl FnMut(ContentHash) -> R,
    ) -> Result<WritePlan, E>
    where
        R: Future<Output = Result<Vec<u8>, E>>,
    {
        for (path, hash) in self.lacking {
            let bytes = read(hash).await?;
            self.operations.push(Operation::Write {
                path: self.root.join(path),
                bytes,
            });
        }
        Ok(WritePlan::new(self.operations, Effect::Written))
    }
}

fn deepest_first(mut directories: Vec<PathBuf>) -> impl Iterator<Item = Operation> {
    directories.sort_by(|a, b| {
        b.components()
            .count()
            .cmp(&a.components().count())
            .then_with(|| a.cmp(b))
    });
    directories.into_iter().map(Operation::RemoveDirectory)
}

impl WritePlan {
    fn new(operations: Vec<Operation>, effect: Effect) -> Self {
        let effect = if operations.is_empty() {
            Effect::Unchanged
        } else {
            effect
        };
        Self { operations, effect }
    }

    /// A plan that leaves a unit as it is, once its address in the home matches the target's.
    pub fn unchanged() -> Self {
        Self::new(Vec::new(), Effect::Unchanged)
    }

    /// Plan changing the one file at `path` to `target` once its state in the home differs: write
    /// the bytes, or remove the existing file when there is no target.
    ///
    /// A unit that is one file is owned individually, including an existing file link.
    pub fn file(path: PathBuf, target: Option<Vec<u8>>) -> Self {
        match target {
            Some(bytes) => Self::new(vec![Operation::Write { path, bytes }], Effect::Written),
            None => Self::new(vec![Operation::RemoveFile(path)], Effect::Removed),
        }
    }

    pub fn effect(&self) -> Effect {
        self.effect
    }

    /// Carry out the plan in order, adding each path it changed to `written`; stops at the
    /// first entry the filesystem refuses, and fails naming it.
    pub async fn execute(self, written: &mut Vec<PathBuf>) -> Result<(), EntryError> {
        for operation in self.operations {
            let (path, result) = match operation {
                Operation::RemoveFile(path) => {
                    let result = tokio::fs::remove_file(&path).await;
                    (path, result)
                }
                Operation::RemoveDirectory(path) => {
                    let result = tokio::fs::remove_dir(&path).await;
                    (path, result)
                }
                Operation::CreateDirectory(path) => {
                    let result = tokio::fs::create_dir_all(&path).await;
                    (path, result)
                }
                Operation::Write { path, bytes } => {
                    let result = crate::file::write(&path, &bytes).await.map(drop);
                    (path, result)
                }
            };
            result.map_err(|error| io(&path, &error))?;
            written.push(path);
        }
        Ok(())
    }
}
