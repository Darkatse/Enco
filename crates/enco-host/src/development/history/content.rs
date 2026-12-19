//! The files of each unit at one side of a comparison: what a registration stored, or what the
//! home holds now.
use super::{Development, DevelopmentError, HistoryPoint};
use crate::development::{EntryError, error::io, read_entry, tree::FileTree};
use enco_core::*;
use enco_kernel::{RegisteredIntent, Registry, Store, StoreError};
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

impl<R: Clone + Into<RegistrationRef>> Side<R> {
    /// The side as a comparison names it; nothing is registered before a scope's first
    /// registration, so that side names no point.
    pub(super) fn point(&self) -> Option<HistoryPoint> {
        match self {
            Self::Nothing => None,
            Self::Registration(registration) => {
                Some(HistoryPoint::Registration(registration.clone().into()))
            }
            Self::Home => Some(HistoryPoint::Home),
        }
    }
}
pub(super) struct Content {
    pub(super) path: IntentPath,
    pub(super) value: Result<FileTree, ContentUnavailable>,
}
pub(super) type Contents = BTreeMap<Unit, Content>;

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
}

/// Classify what reading one unit at `side` gave: its files, or why they cannot be read.
fn read<R: Clone + Into<RegistrationRef>>(
    side: &Side<R>,
    value: Result<FileTree, DevelopmentError>,
) -> Result<Result<FileTree, ContentUnavailable>, DevelopmentError> {
    match (value, side.point()) {
        (Ok(tree), _) => Ok(Ok(tree)),
        (Err(error), Some(point)) => ContentUnavailable::of(point, error).map(Err),
        (Err(error), None) => Err(error),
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
        let mut contents = BTreeMap::new();
        match side {
            Side::Nothing => {}
            Side::Registration(id) => {
                let intent = registry.registered_intent(Some(*id)).await?;
                let config = &intent.accepted()?.configuration;
                let original = self.stored_original(config.source).await;
                let value = original.and_then(single_file);
                contents.insert(
                    Unit::Configuration,
                    Content {
                        path: IntentPath::Configuration,
                        value: read(side, value)?,
                    },
                );
                for (file, registered) in &intent.instructions {
                    let path = IntentPath::Instructions(file.clone());
                    let value = single_file(registered.text.as_str().into());
                    contents.insert(
                        Unit::Instructions(file.clone()),
                        Content {
                            path,
                            value: read(side, value)?,
                        },
                    );
                }
                for (name, plugin) in &intent.plugins {
                    if let Some(source) = plugin.source() {
                        let name = names.plugin_by_id(plugin.id).map_or(name, |(name, _)| name);
                        let value = self.stored_tree(source).await;
                        contents.insert(
                            Unit::Plugin(plugin.id),
                            Content {
                                path: IntentPath::Plugin(name.clone()),
                                value: read(side, value)?,
                            },
                        );
                    }
                }
            }
            Side::Home => {
                let location = IntentPath::Configuration.locate(&self.home);
                let value = tokio::fs::read(&location)
                    .await
                    .map_err(|error| DevelopmentError::from(io(&location, &error)))
                    .and_then(single_file);
                contents.insert(
                    Unit::Configuration,
                    Content {
                        path: IntentPath::Configuration,
                        value: read(side, value)?,
                    },
                );
                let instructions = self.instructions().await;
                if let Some(error) = instructions.unlisted {
                    return Err(error.into());
                }
                for (file, text) in instructions.files {
                    let path = IntentPath::Instructions(file.clone());
                    let value = text
                        .map_err(DevelopmentError::from)
                        .and_then(|text| single_file(text.as_str().into()));
                    contents.insert(
                        Unit::Instructions(file),
                        Content {
                            path,
                            value: read(side, value)?,
                        },
                    );
                }
                for name in self.directories().await? {
                    let unit = names.plugins.get(&name).map_or_else(
                        || Unit::Unregistered(name.clone()),
                        |plugin| Unit::Plugin(plugin.id),
                    );
                    let path = IntentPath::Plugin(name);
                    let value = FileTree::read(&path.locate(&self.home)).await;
                    contents.insert(
                        unit,
                        Content {
                            path,
                            value: read(side, value)?,
                        },
                    );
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
        type Bytes = Option<Result<Vec<u8>, DevelopmentError>>;
        let (configuration, instructions): (Bytes, Bytes) = match side {
            Side::Nothing => (None, None),
            Side::Registration(registration) => {
                let intent = registry.node_intent(Some(registration)).await?;
                let configuration = match &intent.configuration {
                    Some(held) => Some(
                        self.store
                            .get_blob(&held.content.source)
                            .await
                            .map_err(DevelopmentError::from),
                    ),
                    None => None,
                };
                let text = |held: enco_kernel::RegisteredNodeUnit<Instructions>| {
                    Ok(held.content.as_str().into())
                };
                (configuration, intent.instructions.map(text))
            }
            Side::Home => {
                // The file as it is, so one that is no configuration can still be read here.
                let location = IntentPath::Node(NodeUnit::Configuration).locate(&self.home);
                let configuration = read_entry(&location, tokio::fs::read).await;
                let instructions = self.node_home().await.instructions;
                let text = |text: Result<Instructions, EntryError>| {
                    let text = text.map_err(DevelopmentError::from)?;
                    Ok(text.as_str().into())
                };
                (
                    configuration.map_err(DevelopmentError::from).transpose(),
                    instructions.map(text),
                )
            }
        };
        let mut contents = BTreeMap::new();
        for (unit, bytes) in [
            (NodeUnit::Configuration, configuration),
            (NodeUnit::Instructions, instructions),
        ] {
            if let Some(bytes) = bytes {
                contents.insert(
                    Unit::Node(unit),
                    Content {
                        path: IntentPath::Node(unit),
                        value: read(side, bytes.and_then(single_file))?,
                    },
                );
            }
        }
        Ok(contents)
    }
}

/// A unit that is one file, as a tree of that file alone. The unit's path names the file, so
/// its place in the tree says nothing.
fn single_file(bytes: Vec<u8>) -> Result<FileTree, DevelopmentError> {
    FileTree::from_files([("file", bytes)])
}
