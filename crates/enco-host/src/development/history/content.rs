//! Each unit at one side of a comparison, by its address: what a registration holds, or what the
//! home holds now.
//!
//! What a registration stored is named here by its address and not read, so a comparison reads
//! nothing of a unit whose two sides are equal. The home is read once for a comparison, by the
//! first side that is the home, as [`Home`]; every scope takes its units from that reading.
use super::{Development, HistoryPoint};
use crate::{
    development::{
        EntryError,
        directories::{Directories, NameTaken},
        home::Home,
        names::renames,
        scope::RegisteredScope,
        stored::{FileContent, StoredError},
        tree::FileTree,
    },
    store::Manifest,
};
use enco_core::*;
use enco_kernel::{Registry, RegistryError, StoreError};
use serde::Serialize;
use std::{borrow::Cow, collections::BTreeMap};
use tokio::sync::OnceCell;

/// One unit of a comparison, at the path it has on whichever side holds it.
#[derive(PartialEq, Eq, PartialOrd, Ord, Clone)]
pub(super) enum Unit {
    /// A unit that is one file.
    File(IntentPath),
    /// The directory of a plugin, by the name the comparison gives it.
    Plugin(PluginName, PluginId),
    /// The directory of a plugin whose name another plugin has taken, whose own may be a unit
    /// beside it.
    NameTaken(PluginName, PluginId),
    /// A directory in the home that is no plugin's either side has.
    Unregistered(PluginName),
}

impl Unit {
    /// Where the unit is in the home.
    pub(super) fn path(&self) -> IntentPath {
        match self {
            Self::File(path) => path.clone(),
            Self::Plugin(name, _) | Self::NameTaken(name, _) | Self::Unregistered(name) => {
                IntentPath::Plugin(name.clone())
            }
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
    /// The files the Space's `registration` holds at the address `tree`, not read yet.
    Stored {
        registration: RegistrationId,
        tree: ContentHash,
    },
}

impl TreeContent<'_> {
    /// The address of the tree; nothing stored is read for it.
    pub(super) fn hash(&self) -> ContentHash {
        match self {
            Self::Held { manifest, .. } => manifest.hash(),
            Self::Stored { tree, .. } => *tree,
        }
    }
}

/// The units of one side, each with its content or why the home's cannot be read: those that are
/// one file, and those that are a plugin directory.
#[derive(Default)]
pub(super) struct Contents<'a> {
    pub(super) files: BTreeMap<Unit, Result<FileContent, ContentUnavailable>>,
    pub(super) trees: BTreeMap<Unit, Result<TreeContent<'a>, ContentUnavailable>>,
}

impl Contents<'_> {
    /// Put in a unit the home holds as one file, with its exact bytes or why it could not be read.
    fn home_file(&mut self, path: IntentPath, raw: Result<&[u8], &EntryError>) {
        let content = match raw {
            Ok(bytes) => Ok(FileContent::Held(bytes.to_vec())),
            Err(error) => Err(ContentUnavailable::unreadable(error.clone())),
        };
        self.files.insert(Unit::File(path), content);
    }

    /// Leave out the units under a directory of `home` that cannot be listed: what the home
    /// holds of them is unknown, so neither side's are compared.
    pub(super) fn leave_out_unlisted(&mut self, home: &Home) {
        if home.plugins.is_err() {
            self.trees.clear();
        }
        if home.instructions.unlisted.is_some() {
            self.files.retain(|unit, _| {
                !matches!(
                    unit,
                    Unit::File(IntentPath::Instructions(InstructionsFile::Profile(_)))
                )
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

impl ContentUnavailable {
    fn unreadable(error: EntryError) -> Self {
        Self {
            point: HistoryPoint::Home,
            cause: ContentFailure::Unreadable(error),
        }
    }
}

/// Every unit of `scope` that `side` holds; a plugin directory is that of the plugin, and at the
/// name, that `directories` say.
pub(super) fn contents<'a>(
    side: &LoadedSide<'a>,
    scope: Scope,
    directories: &Directories,
) -> Result<Contents<'a>, RegistryError> {
    let mut contents = Contents::default();
    match side {
        LoadedSide::Nothing => {}
        LoadedSide::Registration { registered, .. } => {
            for (path, file) in registered.files()? {
                contents.files.insert(Unit::File(path), Ok(file));
            }
            if let RegisteredScope::Space(intent) = registered.as_ref() {
                let registration = intent.accepted()?.id;
                for (plugin, directory) in directories.plugins() {
                    let Some(tree) = intent.tree_of(plugin) else {
                        continue;
                    };
                    let unit = match directory {
                        Ok(name) => Unit::Plugin(name.clone(), plugin),
                        Err(NameTaken(name)) => Unit::NameTaken(name.clone(), plugin),
                    };
                    let content = TreeContent::Stored { registration, tree };
                    contents.trees.insert(unit, Ok(content));
                }
            }
        }
        LoadedSide::Home(home) => {
            for (path, raw) in home.files(scope) {
                contents.home_file(path, raw);
            }
            if let (Scope::Space, Ok(trees)) = (scope, &home.plugins) {
                for (name, tree) in trees {
                    let unit = match directories.addressed(name) {
                        Some((plugin, directory)) if directory == name => {
                            Unit::Plugin(name.clone(), plugin)
                        }
                        _ => Unit::Unregistered(name.clone()),
                    };
                    let content = match tree {
                        Ok(tree) => Ok(TreeContent::Held {
                            manifest: tree.manifest(),
                            tree,
                        }),
                        Err(error) => Err(ContentUnavailable::unreadable(error.clone())),
                    };
                    contents.trees.insert(unit, content);
                }
            }
        }
    }
    Ok(contents)
}

impl Development {
    /// Have `contents`, those of `registration`, show what a rewind to it would write, where that
    /// is not what `target`, its intent, holds.
    ///
    /// Only `config.toml` may differ: a rewind has it call each plugin what `latest` calls it.
    /// Where one was renamed since, its original is read to tell, also when both sides then turn
    /// out equal.
    pub(super) async fn show_as_rewound(
        &self,
        contents: &mut Contents<'_>,
        registration: &RegistrationRef,
        target: &RegisteredScope,
        latest: &RegisteredScope,
    ) -> Result<(), StoreError> {
        let (RegisteredScope::Space(target), RegisteredScope::Space(latest)) = (target, latest)
        else {
            return Ok(());
        };
        let renames = renames(target, latest);
        let content = match self.renamed_original(target, &renames).await {
            Ok(None) => return Ok(()),
            Ok(Some(text)) => Ok(FileContent::Held(text)),
            Err(StoredError::Content(cause)) => Err(ContentUnavailable {
                point: HistoryPoint::Registration(registration.clone()),
                cause,
            }),
            Err(StoredError::Store(error)) => return Err(error),
        };
        let unit = Unit::File(IntentPath::Configuration);
        contents.files.insert(unit, content);
        Ok(())
    }

    /// Load `side` within `latest`'s scope, reusing `latest` when it names that registration and
    /// reading the home at most once.
    pub(super) async fn load_side<'a>(
        &self,
        registry: &Registry,
        side: Side,
        latest: &'a RegisteredScope,
        home: &'a OnceCell<Home>,
    ) -> Result<LoadedSide<'a>, RegistryError> {
        Ok(match side {
            Side::Nothing => LoadedSide::Nothing,
            Side::Home => LoadedSide::Home(home.get_or_init(|| self.read_home()).await),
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
}
