//! Writing an earlier registration's files back into the home, without registering them.
//!
//! A rewind writes the units of the scope its registration is in, compares addresses and
//! manifests before reading any file bytes, and plans every file operation before it changes any
//! file in the home. Home following writes a unit with the same plans, toward the latest
//! registration.
mod select;

use super::{
    ContentUnavailable, Development, DevelopmentError, Failed, HistoryPoint, Operation,
    RewindArguments, check_cancelled,
    home::{Against, Held, drafted},
    scope::{FileUnit, RegisteredScope, space_files},
    stored::{FileContent, StoredError},
    tree::{Directory, Effect, WriteConflict, WritePlan},
    until_cancelled,
};
use crate::store::{HomeBaselines, Manifest, SourcePath};
use enco_core::{ContentHash, IntentPath, RegistrationRef};
use enco_kernel::{FetchWait, Registry};
use select::{PluginTarget, RewindUnit, scope_error};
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

/// The planned write of one unit.
pub(super) struct UnitWrite {
    pub path: IntentPath,
    pub plan: WritePlan,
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
            let prepared = until_cancelled(cancel, self.prepare(registry, &arguments)).await?;
            let (writes, followed) = prepared;
            let registration = arguments.registration.clone();
            self.apply_rewind(registration, writes, followed.as_ref(), cancel)
                .await
        };
        let result = rewound.await;
        result.map_err(|error| Operation::Rewind(arguments).failed(error))
    }

    /// Plan every write of the rewind `arguments` ask for, in the scope its registration is
    /// in; nothing in the home changes.
    ///
    /// Beside the writes it gives what the latest registration holds of each of the Space's
    /// units, which the baseline of a written unit becomes: the home then differs from it by a
    /// draft of this node. A node's own units have no baseline, and its own registration reads
    /// the node's facts alone, so it does not wait for the control plane.
    async fn prepare(
        &self,
        registry: &Registry,
        arguments: &RewindArguments,
    ) -> Result<(Vec<UnitWrite>, Option<HomeBaselines>), DevelopmentError> {
        let paths = arguments.paths.as_deref();
        let registration = &arguments.registration;
        // The target and the latest are read in the arm of the registration's scope, so the two
        // are of one scope. Which units a rewind writes is each scope's own to say; what the two
        // hold of the units that are one file is read the same way for both.
        let space;
        let (units, mut target, latest, against) = match registration {
            RegistrationRef::Space(id) => {
                space = registry.registered_intent(None).await?;
                let target = registry.registered_intent(Some(*id)).await?;
                let against = self.against(&space).await?;
                let units = self
                    .select_space_units(&against, &target, paths, registration)
                    .await?;
                let (target, latest) = (space_files(&target)?, space_files(&space)?);
                (units, target, latest, Some(against))
            }
            RegistrationRef::Node(id) => {
                let latest = registry.node_intent(None).await?;
                let target = registry.node_intent(Some(id)).await?;
                let selected = latest.rewind_units(&target, paths);
                let selected = selected.map_err(|error| scope_error(error, registration.clone()));
                let units = selected?.into_iter();
                let units = units.map(|unit| RewindUnit::File(FileUnit::Node(unit)));
                let (target, latest) =
                    (RegisteredScope::Node(target), RegisteredScope::Node(latest));
                (units.collect(), target.files()?, latest.files()?, None)
            }
        };
        let selected = units.iter().map(RewindUnit::path).collect();
        let mut planned = Vec::new();
        for unit in units {
            let write = match unit {
                RewindUnit::File(unit) => {
                    let path: IntentPath = unit.clone().into();
                    let registered = latest.get(&unit).map(FileContent::hash);
                    // The node alone registers its own units, so what is registered is their
                    // baseline.
                    let baseline = match &against {
                        Some(against) => against.baseline(&path),
                        None => registered,
                    };
                    let target = target.remove(&unit);
                    self.file_write(path, target, registered, baseline, arguments)
                        .await?
                }
                RewindUnit::Plugin(plugin) => {
                    self.plugin_write(plugin, arguments.overwrite).await?
                }
            };
            planned.push(write);
        }
        let writes = unblocked(planned, selected)?;
        Ok((writes, against.map(Against::into_followed)))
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
        let stored = async |source, registration: RegistrationRef| {
            let manifest = self.stored_manifest(source, FetchWait::Never).await;
            manifest.map_err(|error| content(&path, registration, error))
        };
        let target = match plugin.source {
            Some(source) => Some(stored(source, plugin.target.into()).await?),
            None => None,
        };
        let absent = Manifest::default();
        let changed = target.as_ref().unwrap_or(&absent).changes(&current);
        let edits = if overwrite || changed.is_empty() {
            Vec::new()
        } else {
            let registered = match plugin.registered {
                Some(source) => stored(source, plugin.latest.into()).await?,
                None => Manifest::default(),
            };
            // Stored blobs are removable history. Without the baseline's manifest only the
            // latest registration's files count as registered, which protects more.
            let baseline = self.held_manifest(plugin.baseline).await?;
            let baseline = baseline.as_ref().unwrap_or(&registered);
            unregistered_edits(&root, &changed, &current, baseline, &registered)
        };
        let planned = self
            .directory_plan(directory, target.as_ref(), edits, FetchWait::Never)
            .await
            .map_err(|error| content(&path, plugin.target.into(), error))?;
        Ok(match planned {
            Ok(plan) => Ok(UnitWrite { path, plan }),
            Err(conflicts) => Err(RewindConflict { path, conflicts }),
        })
    }

    /// The write that leaves `directory` holding the files of `target`, or removes it when there
    /// is none; else everything that stands in the way, `edits` first.
    ///
    /// Only the files the directory lacks are read from the store, after nothing stands in the
    /// way.
    pub(super) async fn directory_plan(
        &self,
        directory: Directory,
        target: Option<&Manifest>,
        edits: Vec<WriteConflict>,
        wait: FetchWait,
    ) -> Result<Result<WritePlan, Vec<WriteConflict>>, StoredError> {
        Ok(match target {
            Some(target) => match without_conflicts(edits, directory.plan_toward(target)) {
                Ok(pending) => Ok(pending
                    .complete(|hash| self.stored_file(hash, wait))
                    .await?),
                Err(conflicts) => Err(conflicts),
            },
            None => without_conflicts(edits, directory.plan_removal()),
        })
    }

    /// Plan one unit that is a single file: write `target`, or remove the file when there is
    /// none.
    ///
    /// Unless `arguments.overwrite` is true, a draft blocks the write: content that is neither
    /// `registered`, what the latest registration holds, nor `baseline`. Nothing stored is read
    /// unless the file is to be written.
    async fn file_write(
        &self,
        path: IntentPath,
        target: Option<FileContent>,
        registered: Option<ContentHash>,
        baseline: Option<ContentHash>,
        arguments: &RewindArguments,
    ) -> Result<Result<UnitWrite, RewindConflict>, DevelopmentError> {
        let current = self
            .read_home_file(&path)
            .await?
            .as_deref()
            .map(ContentHash::of);
        if current == target.as_ref().map(FileContent::hash) {
            let plan = WritePlan::unchanged();
            return Ok(Ok(UnitWrite { path, plan }));
        }
        if !arguments.overwrite && Held::of(current, baseline, registered) == Held::Draft {
            let location = path.locate(&self.home);
            return Ok(Err(RewindConflict {
                path,
                conflicts: vec![WriteConflict::Unregistered { path: location }],
            }));
        }
        let plan = self.file_plan(&path, target, FetchWait::Never).await;
        let plan = plan.map_err(|error| content(&path, arguments.registration.clone(), error))?;
        Ok(Ok(UnitWrite { path, plan }))
    }

    /// The write that leaves the file of `path` holding `target`, or removes it when there is
    /// none; stored bytes are read here.
    pub(super) async fn file_plan(
        &self,
        path: &IntentPath,
        target: Option<FileContent>,
        wait: FetchWait,
    ) -> Result<WritePlan, StoredError> {
        let bytes = match target {
            Some(content) => Some(self.content_bytes(content, wait).await?),
            None => None,
        };
        Ok(WritePlan::file(path.locate(&self.home), bytes))
    }

    /// Execute `writes` unit by unit; the baseline of each unit written becomes what `followed`
    /// holds of it.
    async fn apply_rewind(
        &self,
        registration: RegistrationRef,
        writes: Vec<UnitWrite>,
        followed: Option<&HomeBaselines>,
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
                Ok(()) => write
                    .plan
                    .execute(&mut completed)
                    .await
                    .map_err(DevelopmentError::from),
                Err(error) => Err(error),
            };
            if let Err(source) = executed {
                return Err(DevelopmentError::Partial {
                    written: completed,
                    source: Box::new(source),
                });
            }
            if let Some(followed) = followed {
                let entry = followed.get(&write.path).copied();
                self.store
                    .set_home_baselines(vec![(write.path.clone(), entry)])
                    .await?;
            }
            match effect {
                Effect::Unchanged => result.unchanged.push(write.path),
                Effect::Written => result.written.push(write.path),
                Effect::Removed => result.removed.push(write.path),
            }
        }
        Ok(result)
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

fn content(
    path: &IntentPath,
    registration: RegistrationRef,
    error: StoredError,
) -> DevelopmentError {
    match error {
        StoredError::Content(cause) => DevelopmentError::RewindContent {
            path: path.clone(),
            unavailable: Box::new(ContentUnavailable {
                point: HistoryPoint::Registration(registration),
                cause,
            }),
        },
        StoredError::Store(error) => DevelopmentError::Store(error),
    }
}

/// The files among `changed` that hold an unregistered edit, as conflicts under `root`.
///
/// `changed` lists what a rewind would write or remove. A file holds an unregistered edit when
/// it is a draft: neither the `baseline`'s nor that of `registered`, the latest registration.
fn unregistered_edits(
    root: &Path,
    changed: &BTreeSet<&SourcePath>,
    current: &Manifest,
    baseline: &Manifest,
    registered: &Manifest,
) -> Vec<WriteConflict> {
    changed
        .iter()
        .filter(|path| drafted(path, current, baseline, registered))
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
