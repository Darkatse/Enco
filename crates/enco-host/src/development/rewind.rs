//! Writing an earlier registration's files back into the home, without registering them.
//!
//! A rewind writes the units of the scope its registration is in, compares addresses and
//! manifests before reading any file bytes, and plans every file operation before it changes any
//! file in the home.
use super::{
    ContentUnavailable, Development, DevelopmentError, Failed, HistoryPoint, Operation,
    RewindArguments, check_cancelled, read_entry,
    stored::FileContent,
    tree::{Directory, Effect, Ownership, WriteConflict, WritePlan},
    until_cancelled,
};
use crate::store::{Manifest, SourcePath};
use enco_core::{
    ContentHash, IntentPath, NodeRegistrationRef, NodeUnit, PluginName, RegistrationId,
    RegistrationRef,
};
use enco_kernel::{Registry, ScopeError};
use serde::Serialize;
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};
use tokio_util::sync::CancellationToken;

/// What a rewind wrote back into the home.
#[derive(Serialize)]
pub struct Rewound {
    /// The registration whose files were written back.
    pub registration: RegistrationRef,
    /// The paths whose files were written.
    pub written: Vec<IntentPath>,
    /// The plugin directories and instruction files removed, because the registration had
    /// nothing there.
    pub removed: Vec<IntentPath>,
    /// The selected paths that already matched the registration.
    pub unchanged: Vec<IntentPath>,
}

/// What keeps a rewind from writing one path.
#[derive(Debug, Serialize)]
pub struct RewindConflict {
    /// The path the rewind would write.
    pub path: IntentPath,
    /// What stands in the way there.
    pub conflicts: Vec<WriteConflict>,
}

struct UnitWrite {
    path: IntentPath,
    plan: WritePlan,
}

struct PluginTarget {
    name: PluginName,
    /// The source registered by the target registration; absent removes the directory.
    source: Option<ContentHash>,
    /// The source registered by the latest registration, which protects unregistered edits.
    registered: Option<ContentHash>,
}

impl Development {
    /// Write the files of `arguments.registration` back to the selected paths; nothing is
    /// registered.
    ///
    /// Cancelled while it prepares, it ends at once and has written nothing; cancelled while
    /// it writes, it ends before the next unit and says which files it wrote.
    pub async fn rewind(
        &self,
        registry: &Registry,
        arguments: RewindArguments,
        cancel: &CancellationToken,
    ) -> Result<Rewound, Failed> {
        let _operation = self.operation.lock().await;
        let rewound = async {
            let writes = until_cancelled(cancel, self.prepare(registry, &arguments)).await?;
            apply_rewind(arguments.registration.clone(), writes, cancel).await
        };
        let result = rewound.await;
        result.map_err(|error| Operation::Rewind(arguments).failed(error))
    }

    /// Plan every write of the rewind `arguments` ask for, in the scope its registration is
    /// in; nothing in the home changes.
    async fn prepare(
        &self,
        registry: &Registry,
        arguments: &RewindArguments,
    ) -> Result<Vec<UnitWrite>, DevelopmentError> {
        let paths = arguments.paths.as_deref();
        match &arguments.registration {
            RegistrationRef::Space(registration) => {
                self.prepare_rewind(registry, *registration, paths).await
            }
            RegistrationRef::Node(registration) => {
                self.prepare_node_rewind(registry, registration, paths)
                    .await
            }
        }
    }

    /// Plan the units of the Space's intent a rewind to `registration` writes.
    async fn prepare_rewind(
        &self,
        registry: &Registry,
        registration: RegistrationId,
        paths: Option<&[IntentPath]>,
    ) -> Result<Vec<UnitWrite>, DevelopmentError> {
        let latest = registry.registered_intent(None).await?;
        let target = registry.registered_intent(Some(registration)).await?;
        let scope = latest.rewind_scope(&target);
        let selection = match paths {
            Some(paths) => scope.select(paths),
            None => scope.changed(),
        }
        .map_err(|error| scope_error(error, registration.into()))?;
        let explicit = paths.is_some();
        let latest_id = latest.accepted()?.id;
        let selected = selection.paths();
        let mut planned = Vec::new();
        if selection.configuration {
            let target = FileContent::Stored {
                registration: registration.into(),
                source: target.accepted()?.configuration.source,
            };
            let registered = latest.accepted()?.configuration.source;
            let path = IntentPath::Configuration;
            let write = self.file_write(path, Some(target), Some(registered), explicit);
            planned.push(write.await?);
        }
        for (id, name) in selection.plugins {
            let plugin = PluginTarget {
                name,
                source: target
                    .plugin_by_id(id)
                    .and_then(|(_, plugin)| plugin.source()),
                registered: latest
                    .plugin_by_id(id)
                    .and_then(|(_, plugin)| plugin.source()),
            };
            let write = self.plugin_write(plugin, registration, latest_id, explicit);
            planned.push(write.await?);
        }
        for file in selection.instructions {
            let target = target.text_of(&file).map(FileContent::instructions);
            let registered = latest
                .text_of(&file)
                .map(|text| ContentHash::of(text.as_str().as_bytes()));
            let write =
                self.file_write(IntentPath::Instructions(file), target, registered, explicit);
            planned.push(write.await?);
        }
        unblocked(planned, selected)
    }

    /// Plan the units of the node's own intent a rewind to `registration` writes; this reads
    /// the node's facts alone, so it does not wait for the control plane.
    async fn prepare_node_rewind(
        &self,
        registry: &Registry,
        registration: &NodeRegistrationRef,
        paths: Option<&[IntentPath]>,
    ) -> Result<Vec<UnitWrite>, DevelopmentError> {
        let latest = registry.node_intent(None).await?;
        let target = registry.node_intent(Some(registration)).await?;
        let units = latest
            .rewind_units(&target, paths)
            .map_err(|error| scope_error(error, registration.clone().into()))?;
        let explicit = paths.is_some();
        let mut planned = Vec::new();
        for unit in &units {
            let path = IntentPath::Node(*unit);
            let (to, registered) = match unit {
                NodeUnit::Configuration => {
                    let to = target
                        .configuration
                        .as_ref()
                        .map(|held| FileContent::Stored {
                            registration: registration.clone().into(),
                            source: held.content.source,
                        });
                    let registered = latest
                        .configuration
                        .as_ref()
                        .map(|held| held.content.source);
                    (to, registered)
                }
                NodeUnit::Instructions => {
                    let to = target
                        .instructions
                        .as_ref()
                        .map(|held| FileContent::instructions(&held.content));
                    let registered = latest
                        .instructions
                        .as_ref()
                        .map(|held| ContentHash::of(held.content.as_str().as_bytes()));
                    (to, registered)
                }
            };
            planned.push(self.file_write(path, to, registered, explicit).await?);
        }
        let selected = units.into_iter().map(IntentPath::Node).collect();
        unblocked(planned, selected)
    }

    /// Plan one plugin directory from addresses, reading only the manifests and files that differ.
    ///
    /// Nothing stored is read when the directory already holds the target. Without explicit
    /// paths, files with unregistered changes block the write. Whatever blocks it is found
    /// before any file is fetched.
    async fn plugin_write(
        &self,
        plugin: PluginTarget,
        registration: RegistrationId,
        latest: RegistrationId,
        explicit: bool,
    ) -> Result<Result<UnitWrite, RewindConflict>, DevelopmentError> {
        let path = IntentPath::Plugin(plugin.name);
        let root = path.locate(&self.home);
        let directory = Directory::read(&root, Ownership::Source).await?;
        let current = directory.value.manifest();
        if directory.exists().then(|| current.hash()) == plugin.source {
            let plan = WritePlan::unchanged();
            return Ok(Ok(UnitWrite { path, plan }));
        }
        let target = match plugin.source {
            Some(source) => Some(
                self.stored_manifest(source)
                    .await
                    .map_err(|error| content(&path, registration.into(), error))?,
            ),
            None => None,
        };
        let absent = Manifest::default();
        let changed = target.as_ref().unwrap_or(&absent).changes(&current);
        let edits = if explicit || changed.is_empty() {
            Vec::new()
        } else {
            let registered = match plugin.registered {
                Some(source) => self
                    .stored_manifest(source)
                    .await
                    .map_err(|error| content(&path, latest.into(), error))?,
                None => Manifest::default(),
            };
            unregistered_edits(&root, &changed, &current, &registered)
        };
        let plan = match &target {
            Some(target) => match without_conflicts(edits, directory.plan_toward(target)) {
                Ok(pending) => Ok(pending
                    .complete(|hash| self.stored_file(hash))
                    .await
                    .map_err(|error| content(&path, registration.into(), error))?),
                Err(conflicts) => Err(conflicts),
            },
            None => without_conflicts(edits, directory.plan_removal()),
        };
        Ok(match plan {
            Ok(plan) => Ok(UnitWrite { path, plan }),
            Err(conflicts) => Err(RewindConflict { path, conflicts }),
        })
    }

    /// Plan one unit that is a single file: write `target`, or remove the file when there is
    /// none.
    ///
    /// `registered` addresses what the latest registration holds for the unit. Without explicit
    /// paths, a file that holds neither blocks the write, as it holds an unregistered edit.
    /// Nothing stored is read unless the file is to be written.
    async fn file_write(
        &self,
        path: IntentPath,
        target: Option<FileContent>,
        registered: Option<ContentHash>,
        explicit: bool,
    ) -> Result<Result<UnitWrite, RewindConflict>, DevelopmentError> {
        let location = path.locate(&self.home);
        let current = read_entry(&location, tokio::fs::read)
            .await?
            .as_deref()
            .map(ContentHash::of);
        if current == target.as_ref().map(FileContent::hash) {
            let plan = WritePlan::unchanged();
            return Ok(Ok(UnitWrite { path, plan }));
        }
        if !explicit && current != registered {
            return Ok(Err(RewindConflict {
                path,
                conflicts: vec![WriteConflict::Unregistered { path: location }],
            }));
        }
        let bytes = match target {
            None => None,
            Some(FileContent::Held(bytes)) => Some(bytes),
            Some(FileContent::Stored {
                registration,
                source,
            }) => {
                let original = self.stored_original(&registration, source).await;
                Some(original.map_err(|error| content(&path, registration, error))?)
            }
        };
        let plan = WritePlan::file(location, bytes);
        Ok(Ok(UnitWrite { path, plan }))
    }
}

/// Every planned write, unless something in the home blocks one: then the rewind is refused
/// with what blocks each path, and with every path it `selected`.
fn unblocked(
    planned: Vec<Result<UnitWrite, RewindConflict>>,
    selected: Vec<IntentPath>,
) -> Result<Vec<UnitWrite>, DevelopmentError> {
    let mut writes = Vec::new();
    let mut conflicts = Vec::new();
    for plan in planned {
        match plan {
            Ok(write) => writes.push(write),
            Err(blocked) => conflicts.push(blocked),
        }
    }
    if conflicts.is_empty() {
        Ok(writes)
    } else {
        Err(DevelopmentError::RewindRefused {
            conflicts,
            selected,
        })
    }
}

/// Why a rewind to `registration` cannot address what it was asked to.
fn scope_error(error: ScopeError, registration: RegistrationRef) -> DevelopmentError {
    match error {
        ScopeError::Unknown(path) => DevelopmentError::RewindPath { path },
        ScopeError::Collision(name) => DevelopmentError::RewindCollision {
            path: IntentPath::Plugin(name),
        },
        ScopeError::OtherScope(path) => DevelopmentError::RewindScope { path, registration },
    }
}

fn content(
    path: &IntentPath,
    registration: RegistrationRef,
    error: DevelopmentError,
) -> DevelopmentError {
    match ContentUnavailable::of(HistoryPoint::Registration(registration), error) {
        Ok(unavailable) => DevelopmentError::RewindContent {
            path: path.clone(),
            unavailable: Box::new(unavailable),
        },
        Err(error) => error,
    }
}

/// The files among `changed` that hold an unregistered edit, as conflicts under `root`.
///
/// `changed` lists what a rewind would write or remove. A file holds an unregistered edit when
/// its address in `current` is not the one `registered` lists.
fn unregistered_edits(
    root: &Path,
    changed: &BTreeSet<&SourcePath>,
    current: &Manifest,
    registered: &Manifest,
) -> Vec<WriteConflict> {
    changed
        .iter()
        .filter(|path| current.get(path) != registered.get(path))
        .map(|path| WriteConflict::Unregistered {
            path: root.join(path),
        })
        .collect()
}

/// What was `planned` for a directory, or everything that stands in the way of writing it.
///
/// That is the unregistered `edits`, then what the planning itself found.
fn without_conflicts<T>(
    mut edits: Vec<WriteConflict>,
    planned: Result<T, Vec<WriteConflict>>,
) -> Result<T, Vec<WriteConflict>> {
    match planned {
        Ok(planned) if edits.is_empty() => Ok(planned),
        Ok(_) => Err(edits),
        Err(conflicts) => {
            edits.extend(conflicts);
            Err(edits)
        }
    }
}

async fn apply_rewind(
    registration: RegistrationRef,
    writes: Vec<UnitWrite>,
    cancel: &CancellationToken,
) -> Result<Rewound, DevelopmentError> {
    let mut result = Rewound {
        registration,
        written: Vec::new(),
        removed: Vec::new(),
        unchanged: Vec::new(),
    };
    let mut completed: Vec<PathBuf> = Vec::new();
    for write in writes {
        let effect = write.plan.effect();
        let executed = match check_cancelled(cancel) {
            Ok(()) => write.plan.execute(&mut completed).await,
            Err(error) => Err(error),
        };
        if let Err(source) = executed {
            return Err(DevelopmentError::Partial {
                written: completed,
                source: Box::new(source),
            });
        }
        match effect {
            Effect::Unchanged => result.unchanged.push(write.path),
            Effect::Written => result.written.push(write.path),
            Effect::Removed => result.removed.push(write.path),
        }
    }
    Ok(result)
}
