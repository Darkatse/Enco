//! Each unit at one side of a comparison, by its address: what a registration holds, or what the
//! home holds now.
//!
//! What a registration stored is named here by its address and not read, so a comparison reads
//! nothing of a unit whose two sides are equal.
use super::{Development, DevelopmentError, HistoryPoint};
use crate::{
    development::{EntryError, error::io, read_entry, stored::FileContent, tree::FileTree},
    store::Manifest,
};
use enco_core::*;
use enco_kernel::{RegisteredIntent, Registry, StoreError};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(PartialEq, Eq, PartialOrd, Ord, Clone)]
pub(super) enum Unit {
    Configuration,
    Plugin(PluginId),
    Unregistered(PluginName),
    Instructions(InstructionsFile),
    Node(NodeUnit),
}

/// One side of a comparison within one scope, whose registrations are named by `R`.
#[derive(Clone, PartialEq, Eq)]
pub(super) enum Side<R> {
    /// What the scope holds before its first registration: nothing.
    Nothing,
    /// What one registration of the scope accepted.
    Registration(R),
    /// The files in the home now.
    Home,
}

/// What a unit that is a plugin directory holds, known by its address before anything stored is
/// read.
pub(super) enum TreeContent {
    /// Files in hand, read from the home, with the manifest they give.
    Held { manifest: Manifest, tree: FileTree },
    /// The source tree the Space's `registration` holds under `source`, not read yet.
    Stored {
        registration: RegistrationId,
        source: ContentHash,
    },
}

impl TreeContent {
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
pub(super) struct Contents {
    pub(super) files: BTreeMap<Unit, SideEntry<FileContent>>,
    pub(super) trees: BTreeMap<Unit, SideEntry<TreeContent>>,
}

/// One side's content that cannot be read, and why.
#[derive(Debug, Serialize)]
pub struct ContentUnavailable {
    /// The side whose content cannot be read.
    pub point: HistoryPoint,
    /// Why it cannot be read.
    pub cause: ContentFailure,
}

/// Why content cannot be read; other failures stop the comparison.
#[derive(Debug, Serialize)]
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
    /// Classify a read failure of one side; failures of the store itself are not content facts.
    pub(in crate::development) fn of(
        point: HistoryPoint,
        error: DevelopmentError,
    ) -> Result<Self, DevelopmentError> {
        let cause = match error {
            DevelopmentError::Store(StoreError::Blob(hash)) => ContentFailure::Missing {
                hash,
                unreached: Vec::new(),
            },
            DevelopmentError::Store(StoreError::BlobUnobtained { blob, unreached }) => {
                ContentFailure::Missing {
                    hash: blob,
                    unreached,
                }
            }
            DevelopmentError::Corrupt(reason) => ContentFailure::Corrupt { reason },
            DevelopmentError::Entry(error) => ContentFailure::Unreadable(error),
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
            | DevelopmentError::Cancelled) => return Err(error),
        };
        Ok(Self { point, cause })
    }

    fn unreadable(error: EntryError) -> Self {
        Self {
            point: HistoryPoint::Home,
            cause: ContentFailure::Unreadable(error),
        }
    }
}

impl Development {
    /// The Space's units at `side`, each plugin under the name `names` gives it.
    pub(super) async fn contents(
        &self,
        registry: &Registry,
        side: &Side<RegistrationId>,
        names: &RegisteredIntent,
    ) -> Result<Contents, DevelopmentError> {
        let mut contents = Contents::default();
        match side {
            Side::Nothing => {}
            Side::Registration(id) => {
                let intent = registry.registered_intent(Some(*id)).await?;
                let config = &intent.accepted()?.configuration;
                contents.files.insert(
                    Unit::Configuration,
                    SideEntry {
                        path: IntentPath::Configuration,
                        value: Ok(FileContent::Stored {
                            registration: (*id).into(),
                            source: config.source,
                        }),
                    },
                );
                for (file, registered) in &intent.instructions {
                    contents.files.insert(
                        Unit::Instructions(file.clone()),
                        SideEntry {
                            path: IntentPath::Instructions(file.clone()),
                            value: Ok(FileContent::instructions(&registered.text)),
                        },
                    );
                }
                for (name, plugin) in &intent.plugins {
                    if let Some(source) = plugin.source() {
                        let name = names.plugin_by_id(plugin.id).map_or(name, |(name, _)| name);
                        contents.trees.insert(
                            Unit::Plugin(plugin.id),
                            SideEntry {
                                path: IntentPath::Plugin(name.clone()),
                                value: Ok(TreeContent::Stored {
                                    registration: *id,
                                    source,
                                }),
                            },
                        );
                    }
                }
            }
            Side::Home => {
                let location = IntentPath::Configuration.locate(&self.home);
                let value = tokio::fs::read(&location)
                    .await
                    .map(FileContent::Held)
                    .map_err(|error| ContentUnavailable::unreadable(io(&location, &error)));
                contents.files.insert(
                    Unit::Configuration,
                    SideEntry {
                        path: IntentPath::Configuration,
                        value,
                    },
                );
                let instructions = self.instructions().await;
                if let Some(error) = instructions.unlisted {
                    return Err(error.into());
                }
                for (file, text) in instructions.files {
                    let value = text
                        .map(|text| FileContent::instructions(&text))
                        .map_err(ContentUnavailable::unreadable);
                    contents.files.insert(
                        Unit::Instructions(file.clone()),
                        SideEntry {
                            path: IntentPath::Instructions(file),
                            value,
                        },
                    );
                }
                for name in self.directories().await? {
                    let unit = names.plugins.get(&name).map_or_else(
                        || Unit::Unregistered(name.clone()),
                        |plugin| Unit::Plugin(plugin.id),
                    );
                    let path = IntentPath::Plugin(name);
                    let value = match FileTree::read(&path.locate(&self.home)).await {
                        Ok(tree) => Ok(TreeContent::Held {
                            manifest: tree.manifest(),
                            tree,
                        }),
                        Err(error) => Err(ContentUnavailable::of(HistoryPoint::Home, error)?),
                    };
                    contents.trees.insert(unit, SideEntry { path, value });
                }
            }
        }
        Ok(contents)
    }

    /// The units of the node's own intent at `side`.
    pub(super) async fn node_contents(
        &self,
        registry: &Registry,
        side: &Side<NodeRegistrationRef>,
    ) -> Result<Contents, DevelopmentError> {
        let mut contents = Contents::default();
        match side {
            Side::Nothing => {}
            Side::Registration(registration) => {
                let intent = registry.node_intent(Some(registration)).await?;
                if let Some(held) = &intent.configuration {
                    contents.files.insert(
                        Unit::Node(NodeUnit::Configuration),
                        SideEntry {
                            path: IntentPath::Node(NodeUnit::Configuration),
                            value: Ok(FileContent::Stored {
                                registration: registration.clone().into(),
                                source: held.content.source,
                            }),
                        },
                    );
                }
                if let Some(held) = &intent.instructions {
                    contents.files.insert(
                        Unit::Node(NodeUnit::Instructions),
                        SideEntry {
                            path: IntentPath::Node(NodeUnit::Instructions),
                            value: Ok(FileContent::instructions(&held.content)),
                        },
                    );
                }
            }
            Side::Home => {
                let location = IntentPath::Node(NodeUnit::Configuration).locate(&self.home);
                match read_entry(&location, tokio::fs::read).await {
                    Ok(Some(bytes)) => {
                        contents.files.insert(
                            Unit::Node(NodeUnit::Configuration),
                            SideEntry {
                                path: IntentPath::Node(NodeUnit::Configuration),
                                value: Ok(FileContent::Held(bytes)),
                            },
                        );
                    }
                    Ok(None) => {}
                    Err(error) => {
                        contents.files.insert(
                            Unit::Node(NodeUnit::Configuration),
                            SideEntry {
                                path: IntentPath::Node(NodeUnit::Configuration),
                                value: Err(ContentUnavailable::unreadable(error)),
                            },
                        );
                    }
                }
                if let Some(text) = self.node_home().await.instructions {
                    let value = text
                        .map(|text| FileContent::instructions(&text))
                        .map_err(ContentUnavailable::unreadable);
                    contents.files.insert(
                        Unit::Node(NodeUnit::Instructions),
                        SideEntry {
                            path: IntentPath::Node(NodeUnit::Instructions),
                            value,
                        },
                    );
                }
            }
        }
        Ok(contents)
    }
}
