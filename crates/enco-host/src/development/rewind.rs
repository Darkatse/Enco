//! Writing an earlier registration's files back into the home, without registering them.
//!
//! A rewind writes the units of the scope its registration is in, and prepares every file
//! operation before it changes any file in the home.
use super::{
    ContentUnavailable, Development, DevelopmentError, Failed, HistoryPoint, Operation,
    RewindArguments, check_cancelled, read_entry,
    tree::{Directory, Effect, FileTree, Ownership, SourcePath, WriteConflict, WritePlan},
    until_cancelled,
};
use enco_core::{
    ContentHash, Instructions, IntentPath, NodeRegistrationRef, NodeUnit, PluginName,
    RegistrationId, RegistrationRef,
};
use enco_kernel::{RegisteredIntent, Registry, ScopeError, Store};
use serde::Serialize;
use std::{collections::BTreeMap, path::PathBuf};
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
            planned.push(self.configuration_write(&target, &latest, explicit).await?);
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
            let bytes = |text: &Instructions| text.as_str().as_bytes().to_vec();
            let text = target.text_of(&file).map(bytes);
            let registered = latest
                .text_of(&file)
                .map(|text| ContentHash::of(text.as_str().as_bytes()));
            let write = self.file_write(IntentPath::Instructions(file), text, registered, explicit);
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
        let text = |text: &Instructions| text.as_str().as_bytes().to_vec();
        let mut planned = Vec::new();
        for unit in &units {
            let path = IntentPath::Node(*unit);
            // What the target holds for the unit, and the address of what is registered now.
            let (to, registered) = match unit {
                NodeUnit::Configuration => {
                    let to = match &target.configuration {
                        Some(held) => {
                            Some(self.store.get_blob(&held.content.source).await.map_err(
                                |error| content(&path, registration.clone().into(), error.into()),
                            )?)
                        }
                        None => None,
                    };
                    let registered = latest.configuration.as_ref();
                    (to, registered.map(|held| held.content.source))
                }
                NodeUnit::Instructions => {
                    let to = target.instructions.as_ref();
                    let registered = latest.instructions.as_ref();
                    (
                        to.map(|held| text(&held.content)),
                        registered.map(|held| ContentHash::of(&text(&held.content))),
                    )
                }
            };
            let write = self.file_write(path, to, registered, paths.is_some());
            planned.push(write.await?);
        }
        let selected = units.into_iter().map(IntentPath::Node).collect();
        unblocked(planned, selected)
    }

    /// Plan `config.toml`, whose registered bytes the store holds.
    async fn configuration_write(
        &self,
        target: &RegisteredIntent,
        latest: &RegisteredIntent,
        explicit: bool,
    ) -> Result<Result<UnitWrite, RewindConflict>, DevelopmentError> {
        let path = IntentPath::Configuration;
        let (to, registered) = (
            &target.accepted()?.configuration,
            &latest.accepted()?.configuration,
        );
        let bytes = self
            .stored_original(to.source)
            .await
            .map_err(|error| content(&path, to.registration.into(), error))?;
        self.file_write(path, Some(bytes), Some(registered.source), explicit)
            .await
    }

    /// Plan one plugin directory; without explicit paths, files with unregistered changes block it.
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
        let target = match plugin.source {
            Some(source) => Some(
                self.stored_tree(source)
                    .await
                    .map_err(|error| content(&path, registration.into(), error))?,
            ),
            None => None,
        };
        let mut blocked = Vec::new();
        if !explicit {
            let registered = match plugin.registered {
                Some(source) => self
                    .stored_manifest(source)
                    .await
                    .map_err(|error| content(&path, latest.into(), error))?,
                None => BTreeMap::new(),
            };
            blocked.extend(protect(
                &root,
                &directory.value,
                target.as_ref(),
                &registered,
            ));
        }
        let plan = match target {
            Some(target) => directory.plan_write(target),
            None => directory.plan_removal(),
        };
        Ok(match plan {
            Ok(plan) if blocked.is_empty() => Ok(UnitWrite { path, plan }),
            Ok(_) => Err(RewindConflict {
                path,
                conflicts: blocked,
            }),
            Err(conflicts) => {
                blocked.extend(conflicts);
                Err(RewindConflict {
                    path,
                    conflicts: blocked,
                })
            }
        })
    }

    /// Plan one unit that is a single file: write `target`, or remove the file when there is
    /// none.
    ///
    /// `registered` addresses what the latest registration holds for the unit. Without explicit
    /// paths, a file that holds neither blocks the write, as it holds an unregistered edit.
    async fn file_write(
        &self,
        path: IntentPath,
        target: Option<Vec<u8>>,
        registered: Option<ContentHash>,
        explicit: bool,
    ) -> Result<Result<UnitWrite, RewindConflict>, DevelopmentError> {
        let location = path.locate(&self.home);
        let current = read_entry(&location, tokio::fs::read).await?;
        if !explicit && current != target && current.as_deref().map(ContentHash::of) != registered {
            return Ok(Err(RewindConflict {
                path,
                conflicts: vec![WriteConflict::Unregistered { path: location }],
            }));
        }
        let plan = WritePlan::file(location, current.as_deref(), target);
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

/// Files the rewind would change whose bytes differ from their registered value.
fn protect(
    root: &std::path::Path,
    current: &FileTree,
    target: Option<&FileTree>,
    registered: &BTreeMap<SourcePath, ContentHash>,
) -> Vec<WriteConflict> {
    let absent = FileTree::default();
    target
        .unwrap_or(&absent)
        .changes(current)
        .into_iter()
        .filter(|path| {
            current.files.get(*path).map(|bytes| ContentHash::of(bytes))
                != registered.get(*path).copied()
        })
        .map(|path| WriteConflict::Unregistered {
            path: root.join(path),
        })
        .collect()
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
