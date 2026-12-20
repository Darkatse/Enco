//! Each unit at one side of a comparison, by its address: what a registration holds, or what the
//! home holds now.
//!
//! What a registration stored is named here by its address and not read, so a comparison reads
//! nothing of a unit whose two sides are equal. The home is read once for a comparison, by the
//! first side that is the home, as [`Home`]; every scope takes its units from that reading.
use super::{Development, DevelopmentError, HistoryPoint};
use crate::{
    development::{
        EntryError,
        home::Home,
        scope::{FileUnit, RegisteredScope},
        stored::FileContent,
        tree::FileTree,
    },
    store::Manifest,
};
use enco_core::*;
use enco_kernel::{Registry, StoreError};
use serde::Serialize;
use std::{borrow::Cow, collections::BTreeMap};
use tokio::sync::OnceCell;

#[derive(PartialEq, Eq, PartialOrd, Ord, Clone)]
pub(super) enum Unit {
    Configuration,
    Plugin(PluginId),
    Unregistered(PluginName),
    Instructions(InstructionsFile),
    Node(NodeUnit),
}

impl From<FileUnit> for Unit {
    fn from(unit: FileUnit) -> Self {
        match unit {
            FileUnit::Configuration => Self::Configuration,
            FileUnit::Instructions(file) => Self::Instructions(file),
            FileUnit::Node(unit) => Self::Node(unit),
        }
    }
}

impl Unit {
    /// This unit as a single-file unit, or none when it is a plugin directory.
    pub(super) fn file(&self) -> Option<FileUnit> {
        match self {
            Self::Configuration => Some(FileUnit::Configuration),
            Self::Instructions(file) => Some(FileUnit::Instructions(file.clone())),
            Self::Node(unit) => Some(FileUnit::Node(*unit)),
            Self::Plugin(_) | Self::Unregistered(_) => None,
        }
    }
}

/// One side of a comparison within one scope.
#[derive(Clone, PartialEq, Eq)]
pub(super) enum Side {
    /// What the scope holds before its first registration: nothing.
    Nothing,
    /// What one registration of the scope accepted.
    Registration(RegistrationRef),
    /// The files in the home now.
    Home,
}

/// One side of a comparison, with what it holds read: a registration's intent, or the home.
pub(super) enum LoadedSide<'a> {
    /// What the scope holds before its first registration: nothing.
    Nothing,
    /// What `registration` accepted, which is `registered`.
    Registration {
        registration: RegistrationRef,
        registered: Cow<'a, RegisteredScope>,
    },
    /// The home, as the comparison read it.
    Home(&'a Home),
}

/// What a unit that is a plugin directory holds, known by its address before anything stored is
/// read.
pub(super) enum TreeContent<'a> {
    /// Files in hand, as the home was read, with the manifest they give.
    Held {
        manifest: Manifest,
        tree: &'a FileTree,
    },
    /// The source tree the Space's `registration` holds under `source`, not read yet.
    Stored {
        registration: RegistrationId,
        source: ContentHash,
    },
}

impl TreeContent<'_> {
    /// The address of the tree; nothing stored is read for it.
    pub(super) fn hash(&self) -> ContentHash {
        match self {
            Self::Held { manifest, .. } => manifest.hash(),
            Self::Stored { source, .. } => *source,
        }
    }
}

/// One unit at one side: where it is in the home, and its content or why the home's cannot be
/// read.
pub(super) struct SideEntry<C> {
    pub(super) path: IntentPath,
    pub(super) value: Result<C, ContentUnavailable>,
}

/// The units of one side: those that are one file, and those that are a plugin directory.
#[derive(Default)]
pub(super) struct Contents<'a> {
    pub(super) files: BTreeMap<Unit, SideEntry<FileContent>>,
    pub(super) trees: BTreeMap<Unit, SideEntry<TreeContent<'a>>>,
}

impl Contents<'_> {
    /// Put in a unit the home holds as one file, with its exact bytes or why it could not be read.
    fn home_file(&mut self, unit: FileUnit, raw: Result<&[u8], &EntryError>) {
        let value = match raw {
            Ok(bytes) => Ok(FileContent::Held(bytes.to_vec())),
            Err(error) => Err(ContentUnavailable::unreadable(error.clone())),
        };
        let path = unit.clone().into();
        self.files.insert(unit.into(), SideEntry { path, value });
    }

    /// Leave out the units under a directory of `home` that cannot be listed: what the home
    /// holds of them is unknown, so neither side's are compared.
    pub(super) fn leave_out_unlisted(&mut self, home: &Home) {
        if home.plugins.is_err() {
            self.trees.clear();
        }
        if home.instructions.unlisted.is_some() {
            self.files.retain(|unit, _| {
                !matches!(unit, Unit::Instructions(InstructionsFile::Profile(_)))
            });
        }
    }
}

/// One side's content that cannot be read, and why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ContentUnavailable {
    /// The side whose content cannot be read.
    pub point: HistoryPoint,
    /// Why it cannot be read.
    pub cause: ContentFailure,
}

/// Why content cannot be read; other failures stop the comparison.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ContentFailure {
    /// No node gave the content: this node does not hold it, and no node that answered gave
    /// it. Stored blobs are removable history.
    Missing {
        /// The address of the missing content.
        hash: ContentHash,
        /// The nodes that could not be asked or did not answer, which may hold it.
        ///
        /// Empty when every other node answered without giving it, when there is no other
        /// node, and for content that only this node ever held.
        unreached: Vec<NodeName>,
    },
    /// The stored content cannot be read back.
    Corrupt {
        /// What is malformed.
        reason: String,
    },
    /// The files in the home cannot be read.
    Unreadable(EntryError),
}

impl ContentFailure {
    /// Classify a failure to read content; failures of the store itself are not content facts.
    pub(in crate::development) fn of(error: DevelopmentError) -> Result<Self, DevelopmentError> {
        Ok(match error {
            DevelopmentError::Store(StoreError::Blob(hash)) => Self::Missing {
                hash,
                unreached: Vec::new(),
            },
            DevelopmentError::Store(StoreError::BlobUnobtained { blob, unreached }) => {
                Self::Missing {
                    hash: blob,
                    unreached,
                }
            }
            DevelopmentError::Corrupt(reason) => Self::Corrupt { reason },
            DevelopmentError::Entry(error) => Self::Unreadable(error),
            error @ (DevelopmentError::Store(_)
            | DevelopmentError::Build { .. }
            | DevelopmentError::Registry(_)
            | DevelopmentError::Host(_)
            | DevelopmentError::NameTaken { .. }
            | DevelopmentError::DirectoryExists { .. }
            | DevelopmentError::NoSource { .. }
            | DevelopmentError::AmbiguousRename { .. }
            | DevelopmentError::Preparation(_)
            | DevelopmentError::Moved(_)
            | DevelopmentError::NodeStands { .. }
            | DevelopmentError::Partial { .. }
            | DevelopmentError::RewindRefused { .. }
            | DevelopmentError::RewindPath { .. }
            | DevelopmentError::RewindScope { .. }
            | DevelopmentError::ComparedScopes { .. }
            | DevelopmentError::RewindCollision { .. }
            | DevelopmentError::RewindContent { .. }
            | DevelopmentError::WriteConflicts { .. }
            | DevelopmentError::Conflicted { .. }
            | DevelopmentError::Cancelled) => return Err(error),
        })
    }
}

impl ContentUnavailable {
    /// Classify a read failure of the side at `point`, as [`ContentFailure::of`] does.
    pub(in crate::development) fn of(
        point: HistoryPoint,
        error: DevelopmentError,
    ) -> Result<Self, DevelopmentError> {
        let cause = ContentFailure::of(error)?;
        Ok(Self { point, cause })
    }

    fn unreadable(error: EntryError) -> Self {
        Self {
            point: HistoryPoint::Home,
            cause: ContentFailure::Unreadable(error),
        }
    }
}

/// Every unit `side` holds of the scope `names` is in; a plugin directory is at the name `names`
/// gives its plugin.
pub(super) fn contents<'a>(
    side: &LoadedSide<'a>,
    names: &RegisteredScope,
) -> Result<Contents<'a>, DevelopmentError> {
    let mut contents = Contents::default();
    match side {
        LoadedSide::Nothing => {}
        LoadedSide::Registration { registered, .. } => {
            for (unit, file) in registered.files()? {
                let path = unit.clone().into();
                contents.files.insert(
                    unit.into(),
                    SideEntry {
                        path,
                        value: Ok(file),
                    },
                );
            }
            if let (RegisteredScope::Space(intent), RegisteredScope::Space(names)) =
                (registered.as_ref(), names)
            {
                let registration = intent.accepted()?.id;
                for (name, plugin) in &intent.plugins {
                    if let Some(source) = plugin.source() {
                        let name = names.plugin_by_id(plugin.id).map_or(name, |(name, _)| name);
                        contents.trees.insert(
                            Unit::Plugin(plugin.id),
                            SideEntry {
                                path: IntentPath::Plugin(name.clone()),
                                value: Ok(TreeContent::Stored {
                                    registration,
                                    source,
                                }),
                            },
                        );
                    }
                }
            }
        }
        LoadedSide::Home(home) => {
            for (unit, raw) in home.files(names.scope()) {
                contents.home_file(unit, raw);
            }
            if let (RegisteredScope::Space(names), Ok(directories)) = (names, &home.plugins) {
                for (name, tree) in directories {
                    let unit = names.plugins.get(name).map_or_else(
                        || Unit::Unregistered(name.clone()),
                        |plugin| Unit::Plugin(plugin.id),
                    );
                    let path = IntentPath::Plugin(name.clone());
                    let value = match tree {
                        Ok(tree) => Ok(TreeContent::Held {
                            manifest: tree.manifest(),
                            tree,
                        }),
                        Err(error) => Err(ContentUnavailable::unreadable(error.clone())),
                    };
                    contents.trees.insert(unit, SideEntry { path, value });
                }
            }
        }
    }
    Ok(contents)
}

impl Development {
    /// Load `side` within `latest`'s scope, reusing `latest` when it names that registration and
    /// reading the home at most once.
    pub(super) async fn load_side<'a>(
        &self,
        registry: &Registry,
        side: Side,
        latest: &'a RegisteredScope,
        home: &'a OnceCell<Home>,
    ) -> Result<LoadedSide<'a>, DevelopmentError> {
        Ok(match side {
            Side::Nothing => LoadedSide::Nothing,
            Side::Home => LoadedSide::Home(self.home_once(home).await?),
            Side::Registration(registration) => {
                let registered = if latest.registration()?.as_ref() == Some(&registration) {
                    Cow::Borrowed(latest)
                } else {
                    Cow::Owned(RegisteredScope::at(registry, &registration).await?)
                };
                LoadedSide::Registration {
                    registration,
                    registered,
                }
            }
        })
    }

    /// The home as this comparison reads it: once, by whichever side first is the home.
    async fn home_once<'a>(&self, home: &'a OnceCell<Home>) -> Result<&'a Home, DevelopmentError> {
        home.get_or_try_init(|| self.read_home()).await
    }
}
