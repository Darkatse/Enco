//! Comparing two sides unit by unit and file by file, reading what is stored only where
//! addresses differ.
use super::content::{ContentUnavailable, Contents, SideEntry, TreeContent, Unit};
use super::{Development, DevelopmentError, FileDiff, FileDifference, HistoryPoint, UnitDiff};
use crate::{
    development::stored::{FileContent, StoredError},
    store::{Manifest, SourcePath},
};
use enco_core::{IntentPath, PluginId, RegistrationRef};
use enco_kernel::FetchWait;
use std::{borrow::Cow, collections::BTreeMap};

/// One unit's content at each side; a side that has no such unit holds none.
struct Pair<C> {
    path: IntentPath,
    before: Option<Result<C, ContentUnavailable>>,
    after: Option<Result<C, ContentUnavailable>>,
}

/// Why the files of one unit were not compared.
enum Unread {
    /// One side's content cannot be read, which the unit states in place of its files.
    Unavailable(ContentUnavailable),
    /// The comparison itself failed, which ends it.
    Failed(DevelopmentError),
}

impl From<ContentUnavailable> for Unread {
    fn from(unavailable: ContentUnavailable) -> Self {
        Self::Unavailable(unavailable)
    }
}

impl Unread {
    /// Classify the failure of reading what `registration` holds.
    fn at(registration: impl Into<RegistrationRef>) -> impl FnOnce(StoredError) -> Self {
        let point = HistoryPoint::Registration(registration.into());
        move |error| match error {
            StoredError::Content(cause) => Self::Unavailable(ContentUnavailable { point, cause }),
            StoredError::Store(error) => Self::Failed(DevelopmentError::Store(error)),
        }
    }
}

fn pair_sides<C>(
    before: BTreeMap<Unit, SideEntry<C>>,
    after: BTreeMap<Unit, SideEntry<C>>,
) -> BTreeMap<Unit, Pair<C>> {
    let mut pairs: BTreeMap<_, _> = before
        .into_iter()
        .map(|(unit, entry)| {
            (
                unit,
                Pair {
                    path: entry.path,
                    before: Some(entry.value),
                    after: None,
                },
            )
        })
        .collect();
    for (unit, entry) in after {
        match pairs.entry(unit) {
            std::collections::btree_map::Entry::Occupied(mut occupied) => {
                occupied.get_mut().path = entry.path;
                occupied.get_mut().after = Some(entry.value);
            }
            std::collections::btree_map::Entry::Vacant(vacant) => {
                vacant.insert(Pair {
                    path: entry.path,
                    before: None,
                    after: Some(entry.value),
                });
            }
        }
    }
    pairs
}

/// A unit's entry in a comparison: its files that differ, or why one side cannot be read; none
/// when no file differs.
fn unit_diff(
    path: IntentPath,
    plugin: Option<PluginId>,
    files: Result<Vec<FileDiff>, Unread>,
) -> Result<Option<UnitDiff>, DevelopmentError> {
    let (files, unavailable) = match files {
        Ok(files) if files.is_empty() => return Ok(None),
        Ok(files) => (files, None),
        Err(Unread::Unavailable(reason)) => (Vec::new(), Some(reason)),
        Err(Unread::Failed(error)) => return Err(error),
    };
    Ok(Some(UnitDiff {
        path,
        plugin,
        files,
        unavailable,
    }))
}

impl Development {
    /// The units that differ between `before` and `after`.
    ///
    /// Content that cannot be read is stated in its unit and the comparison goes on; any other
    /// failure ends it.
    pub(super) async fn compare_contents(
        &self,
        before: Contents<'_>,
        after: Contents<'_>,
    ) -> Result<BTreeMap<Unit, UnitDiff>, DevelopmentError> {
        let mut diffs = BTreeMap::new();
        for (unit, pair) in pair_sides(before.files, after.files) {
            let files = self.compare_file(&pair.path, pair.before, pair.after).await;
            if let Some(diff) = unit_diff(pair.path, None, files)? {
                diffs.insert(unit, diff);
            }
        }
        for (unit, pair) in pair_sides(before.trees, after.trees) {
            let plugin = match &unit {
                Unit::Plugin(id) => Some(*id),
                Unit::Configuration
                | Unit::Unregistered(_)
                | Unit::Instructions(_)
                | Unit::Node(_) => None,
            };
            let files = self.compare_tree(&pair.path, pair.before, pair.after).await;
            if let Some(diff) = unit_diff(pair.path, plugin, files)? {
                diffs.insert(unit, diff);
            }
        }
        Ok(diffs)
    }

    /// The difference of a unit that is one file, named `name`; none when both sides hold the
    /// same bytes, which their addresses say without reading what is stored.
    async fn compare_file(
        &self,
        name: &IntentPath,
        before: Option<Result<FileContent, ContentUnavailable>>,
        after: Option<Result<FileContent, ContentUnavailable>>,
    ) -> Result<Vec<FileDiff>, Unread> {
        let (before, after) = (before.transpose()?, after.transpose()?);
        if before.as_ref().map(FileContent::hash) == after.as_ref().map(FileContent::hash) {
            return Ok(Vec::new());
        }
        let old = self.file_bytes(before).await?;
        let new = self.file_bytes(after).await?;
        Ok(vec![file_diff(
            name.to_string(),
            old.as_deref(),
            new.as_deref(),
        )])
    }

    /// The files that differ in a plugin directory at `name`.
    ///
    /// Sides with the same address are equal and nothing of them is read. Otherwise their
    /// manifests are compared, and only the files whose addresses differ are read. A side
    /// without the directory holds no files, as an empty directory does.
    async fn compare_tree(
        &self,
        name: &IntentPath,
        before: Option<Result<TreeContent<'_>, ContentUnavailable>>,
        after: Option<Result<TreeContent<'_>, ContentUnavailable>>,
    ) -> Result<Vec<FileDiff>, Unread> {
        let (before, after) = (before.transpose()?, after.transpose()?);
        if before.as_ref().map(TreeContent::hash) == after.as_ref().map(TreeContent::hash) {
            return Ok(Vec::new());
        }
        let old = self.tree_manifest(before.as_ref()).await?;
        let new = self.tree_manifest(after.as_ref()).await?;
        let mut files = Vec::new();
        for path in new.changes(&old) {
            let was = self.tree_file(before.as_ref(), &old, path).await?;
            let now = self.tree_file(after.as_ref(), &new, path).await?;
            files.push(file_diff(
                format!("{name}/{path}"),
                was.as_deref(),
                now.as_deref(),
            ));
        }
        Ok(files)
    }

    /// The bytes of a unit that is one file at one side; none when the side has no such file.
    async fn file_bytes(&self, content: Option<FileContent>) -> Result<Option<Vec<u8>>, Unread> {
        match content {
            None => Ok(None),
            Some(FileContent::Held(bytes)) => Ok(Some(bytes)),
            Some(FileContent::Stored {
                registration,
                source,
            }) => {
                let original = self
                    .stored_original(&registration, source, FetchWait::Never)
                    .await;
                original.map(Some).map_err(Unread::at(registration))
            }
        }
    }

    /// The manifest of a plugin directory at one side; that of no files when the side has no
    /// such directory.
    async fn tree_manifest<'a>(
        &self,
        side: Option<&'a TreeContent<'_>>,
    ) -> Result<Cow<'a, Manifest>, Unread> {
        match side {
            None => Ok(Cow::Owned(Manifest::default())),
            Some(TreeContent::Held { manifest, .. }) => Ok(Cow::Borrowed(manifest)),
            Some(TreeContent::Stored {
                registration,
                source,
            }) => {
                let manifest = self.stored_manifest(*source, FetchWait::Never).await;
                manifest.map(Cow::Owned).map_err(Unread::at(*registration))
            }
        }
    }

    /// The bytes of the file at `path` in a plugin directory at one side, whose `manifest` is in
    /// hand; none when the side has no such file.
    async fn tree_file<'a>(
        &self,
        side: Option<&'a TreeContent<'_>>,
        manifest: &Manifest,
        path: &SourcePath,
    ) -> Result<Option<Cow<'a, [u8]>>, Unread> {
        match side {
            None => Ok(None),
            Some(TreeContent::Held { tree, .. }) => Ok(tree
                .files
                .get(path)
                .map(|bytes| Cow::Borrowed(bytes.as_slice()))),
            Some(TreeContent::Stored { registration, .. }) => match manifest.get(path) {
                None => Ok(None),
                Some(hash) => {
                    let file = self.stored_file(hash, FetchWait::Never).await;
                    file.map(|bytes| Some(Cow::Owned(bytes)))
                        .map_err(Unread::at(*registration))
                }
            },
        }
    }
}

fn file_diff(name: String, before: Option<&[u8]>, after: Option<&[u8]>) -> FileDiff {
    let old = before.unwrap_or(&[]);
    let new = after.unwrap_or(&[]);
    let change = if old.is_empty() && new.is_empty() {
        if after.is_some() {
            FileDifference::AddedEmpty
        } else {
            FileDifference::RemovedEmpty
        }
    } else {
        match (std::str::from_utf8(old), std::str::from_utf8(new)) {
            (Ok(old), Ok(new)) if !old.contains('\0') && !new.contains('\0') => {
                FileDifference::Text {
                    diff: similar::TextDiff::from_lines(old, new)
                        .unified_diff()
                        .header(
                            &if before.is_some() {
                                format!("a/{name}")
                            } else {
                                "/dev/null".into()
                            },
                            &if after.is_some() {
                                format!("b/{name}")
                            } else {
                                "/dev/null".into()
                            },
                        )
                        .to_string(),
                }
            }
            _ => FileDifference::Binary,
        }
    };
    FileDiff { path: name, change }
}
