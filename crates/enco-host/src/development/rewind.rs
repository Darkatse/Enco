//! Writing an earlier registration's files back into the home, without registering them.
//!
//! A rewind writes the units of the scope its registration is in, compares addresses and
//! manifests before reading any file bytes, and plans every file operation before it changes any
//! file in the home.
use super::{
    ContentUnavailable, Development, DevelopmentError, Failed, HistoryPoint, Operation,
    RewindArguments, check_cancelled,
    scope::{FileUnit, RegisteredScope},
    stored::FileContent,
    tree::{Effect, WriteConflict, WritePlan},
    until_cancelled,
};
use crate::store::{Manifest, SourcePath};
use enco_core::{ContentHash, IntentPath, PluginName, RegistrationId, RegistrationRef};
use enco_kernel::{RegisteredIntent, Registry, RewindSelection, ScopeError};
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

/// One unit a rewind writes.
enum RewindUnit {
    /// A unit that is one file; each registration's files say what it holds of it.
    File(FileUnit),
    /// A plugin directory of the Space.
    Plugin(PluginTarget),
}

impl RewindUnit {
    /// The unit as a rewind's arguments name it.
    fn path(&self) -> IntentPath {
        match self {
            Self::File(unit) => unit.clone().into(),
            Self::Plugin(plugin) => IntentPath::Plugin(plugin.name.clone()),
        }
    }
}

struct PluginTarget {
    name: PluginName,
    /// The source registered by the target registration; absent removes the directory.
    source: Option<ContentHash>,
    /// The source registered by the latest registration, which protects unregistered edits.
    registered: Option<ContentHash>,
    /// The registration being rewound to.
    target: RegistrationId,
    /// The latest registration accepted.
    latest: RegistrationId,
}

/// The units `selection` names among the Space's intent, in the order a rewind writes them.
///
/// That is `config.toml`, the plugin directories, then the files of standing instructions.
fn space_units(
    selection: RewindSelection,
    target: &RegisteredIntent,
    latest: &RegisteredIntent,
) -> Result<Vec<RewindUnit>, DevelopmentError> {
    let source = |intent: &RegisteredIntent, id| {
        let plugin = intent.plugin_by_id(id);
        plugin.and_then(|(_, plugin)| plugin.source())
    };
    let (target_id, latest_id) = (target.accepted()?.id, latest.accepted()?.id);
    let configuration = selection
        .configuration
        .then_some(RewindUnit::File(FileUnit::Configuration));
    let plugins = selection.plugins.into_iter().map(|(id, name)| {
        RewindUnit::Plugin(PluginTarget {
            name,
            source: source(target, id),
            registered: source(latest, id),
            target: target_id,
            latest: latest_id,
        })
    });
    let instructions = selection.instructions.into_iter();
    let instructions = instructions.map(|file| RewindUnit::File(FileUnit::Instructions(file)));
    Ok(configuration
        .into_iter()
        .chain(plugins)
        .chain(instructions)
        .collect())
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
    ///
    /// A node's own registration reads the node's facts alone, so it does not wait for the
    /// control plane.
    async fn prepare(
        &self,
        registry: &Registry,
        arguments: &RewindArguments,
    ) -> Result<Vec<UnitWrite>, DevelopmentError> {
        let paths = arguments.paths.as_deref();
        let unaddressed = |error| scope_error(error, arguments.registration.clone());
        // The target and the latest are read in the arm of the registration's scope, so the two
        // are of one scope. Which units a rewind writes is each scope's own to say; what the two
        // hold of the units that are one file is read the same way for both.
        let (units, mut target, latest) = match &arguments.registration {
            RegistrationRef::Space(id) => {
                let latest = registry.registered_intent(None).await?;
                let target = registry.registered_intent(Some(*id)).await?;
                let scope = latest.rewind_scope(&target);
                let selection = match paths {
                    Some(paths) => scope.select(paths),
                    None => scope.changed(),
                };
                let units = space_units(selection.map_err(unaddressed)?, &target, &latest)?;
                let (target, latest) = (
                    RegisteredScope::Space(target),
                    RegisteredScope::Space(latest),
                );
                (units, target.files()?, latest.files()?)
            }
            RegistrationRef::Node(id) => {
                let latest = registry.node_intent(None).await?;
                let target = registry.node_intent(Some(id)).await?;
                let selected = latest.rewind_units(&target, paths);
                let selected = selected.map_err(unaddressed)?.into_iter();
                let units = selected.map(|unit| RewindUnit::File(FileUnit::Node(unit)));
                let (target, latest) =
                    (RegisteredScope::Node(target), RegisteredScope::Node(latest));
                (units.collect(), target.files()?, latest.files()?)
            }
        };
        let selected = units.iter().map(RewindUnit::path).collect();
        let mut planned = Vec::new();
        for unit in units {
            let write = match unit {
                RewindUnit::File(unit) => {
                    let registered = latest.get(&unit).map(FileContent::hash);
                    let content = target.remove(&unit);
                    self.file_write(unit.into(), content, registered, arguments.overwrite)
                        .await?
                }
                RewindUnit::Plugin(plugin) => {
                    self.plugin_write(plugin, arguments.overwrite).await?
                }
            };
            planned.push(write);
        }
        unblocked(planned, selected)
    }

    /// Plan one plugin directory from addresses, reading only the manifests and files that differ.
    ///
    /// Nothing stored is read when the directory already holds the target. Unless `overwrite` is
    /// true, files with unregistered changes block the write. Whatever blocks it is found before
    /// any file is fetched.
    async fn plugin_write(
        &self,
        plugin: PluginTarget,
        overwrite: bool,
    ) -> Result<Result<UnitWrite, RewindConflict>, DevelopmentError> {
        let directory = self.read_plugin_directory(&plugin.name).await?;
        let path = IntentPath::Plugin(plugin.name);
        let root = path.locate(&self.home);
        let current = directory.value.manifest();
        if directory.exists().then(|| current.hash()) == plugin.source {
            let plan = WritePlan::unchanged();
            return Ok(Ok(UnitWrite { path, plan }));
        }
        let target = match plugin.source {
            Some(source) => Some(
                self.stored_manifest(source)
                    .await
                    .map_err(|error| content(&path, plugin.target.into(), error))?,
            ),
            None => None,
        };
        let absent = Manifest::default();
        let changed = target.as_ref().unwrap_or(&absent).changes(&current);
        let edits = if overwrite || changed.is_empty() {
            Vec::new()
        } else {
            let registered = match plugin.registered {
                Some(source) => self
                    .stored_manifest(source)
                    .await
                    .map_err(|error| content(&path, plugin.latest.into(), error))?,
                None => Manifest::default(),
            };
            unregistered_edits(&root, &changed, &current, &registered)
        };
        let plan = match &target {
            Some(target) => match without_conflicts(edits, directory.plan_toward(target)) {
                Ok(pending) => Ok(pending
                    .complete(|hash| self.stored_file(hash))
                    .await
                    .map_err(|error| content(&path, plugin.target.into(), error))?),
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
    /// `registered` addresses what the latest registration holds for the unit. Unless `overwrite`
    /// is true, a file that holds neither blocks the write, as it holds an unregistered edit.
    /// Nothing stored is read unless the file is to be written.
    async fn file_write(
        &self,
        path: IntentPath,
        target: Option<FileContent>,
        registered: Option<ContentHash>,
        overwrite: bool,
    ) -> Result<Result<UnitWrite, RewindConflict>, DevelopmentError> {
        let location = path.locate(&self.home);
        let current = self
            .read_home_file(&path)
            .await?
            .as_deref()
            .map(ContentHash::of);
        if current == target.as_ref().map(FileContent::hash) {
            let plan = WritePlan::unchanged();
            return Ok(Ok(UnitWrite { path, plan }));
        }
        if !overwrite && current != registered {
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
