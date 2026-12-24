//! Writing an earlier registration's files back into the home, without registering them.
//!
//! A rewind writes the units of the scope its registration is in, compares addresses and
//! manifests before reading any file bytes, and plans every file operation before it changes any
//! file in the home. Names are not rewound: a plugin's directory is written where it is now, and
//! `config.toml` calls each plugin what it is called now, so its original is read before it is
//! compared where one was renamed since. Home following writes a unit with the same plans, toward
//! the latest registration.
mod select;

use super::{
    CommonError, ContentUnavailable, Development, Failed, HistoryPoint, RewindArguments,
    check_cancelled,
    home::{Held, drafted},
    names::renames,
    scope::{node_files, space_files},
    stored::{FileContent, StoredError},
    tree::{Directory, Effect, WriteConflict, WritePlan},
    until_cancelled,
};
use crate::store::{HomeBaselines, Manifest, SourcePath};
use enco_core::{ContentHash, IntentPath, RegistrationRef, code};
use enco_kernel::{FetchWait, Registry};
use select::{FileTarget, PluginTarget, RewindUnit};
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
    /// The paths removed, because the file or plugin did not exist at the registration.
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

/// Why writing an earlier registration back failed.
#[derive(Debug)]
pub enum RewindFailure {
    /// A path of the other scope than the registration's was named.
    OtherScope {
        /// The path as the rewind named it.
        path: IntentPath,
        /// The registration the rewind named.
        registration: RegistrationRef,
    },
    /// Nothing is at a path that was named: neither the latest nor the target registration has
    /// it, nor does the home or its baseline.
    UnknownPath(IntentPath),
    /// A removed plugin would be written back whose name another plugin has now.
    NameTaken(IntentPath),
    /// Something no registration holds would be overwritten or removed.
    Blocked {
        /// What stands in the way, for each path.
        conflicts: Vec<RewindConflict>,
        /// Every path the rewind selected.
        selected: Vec<IntentPath>,
    },
    /// Registered content that was to be written cannot be read.
    Unavailable {
        /// The path the content was to be written to.
        path: IntentPath,
        /// Whose content it is, and why it cannot be read.
        content: Box<ContentUnavailable>,
    },
    /// What any operation may meet.
    Common(CommonError),
}

impl RewindFailure {
    pub(super) fn code(&self) -> &'static str {
        match self {
            Self::OtherScope { .. } | Self::UnknownPath(_) => code::TOOL_INVALID_ARGUMENTS,
            Self::NameTaken(_) | Self::Blocked { .. } | Self::Unavailable { .. } => {
                code::TOOL_FAILED
            }
            Self::Common(error) => error.code(),
        }
    }
}

impl<E: Into<CommonError>> From<E> for RewindFailure {
    fn from(error: E) -> Self {
        Self::Common(error.into())
    }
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
    ) -> Result<Rewound, Box<Failed>> {
        let _operation = self.operation.lock().await;
        let mut written = Vec::new();
        let rewound = async {
            let prepared = until_cancelled(cancel, self.prepare(registry, &arguments)).await??;
            let (writes, followed) = prepared;
            let registration = arguments.registration.clone();
            self.write_back(
                registration,
                writes,
                followed.as_ref(),
                cancel,
                &mut written,
            )
            .await
        };
        let rewound = rewound.await;
        rewound.map_err(|cause| {
            Box::new(Failed::Rewind {
                arguments,
                written,
                cause,
            })
        })
    }

    /// Plan every write of the rewind `arguments` ask for, in the scope its registration is
    /// in; nothing in the home changes.
    ///
    /// Beside the writes it gives what the latest registration holds of each of the Space's
    /// units, which the baseline of a written unit becomes: the home then differs from it by a
    /// draft of this node. For a node's own units there is none to record. A rewind of them
    /// reads the node's facts alone, so it does not wait for the control plane.
    async fn prepare(
        &self,
        registry: &Registry,
        arguments: &RewindArguments,
    ) -> Result<(Vec<UnitWrite>, Option<HomeBaselines>), RewindFailure> {
        let paths = arguments.paths.as_deref();
        let registration = &arguments.registration;
        let elsewhere = |path: &&IntentPath| path.scope() != registration.scope();
        if let Some(path) = paths.into_iter().flatten().find(elsewhere) {
            return Err(RewindFailure::OtherScope {
                path: path.clone(),
                registration: registration.clone(),
            });
        }
        let (units, followed) = match registration {
            RegistrationRef::Space(id) => {
                let latest = registry.registered_intent(None).await?;
                let target = registry.registered_intent(Some(*id)).await?;
                let against = self.against(&latest).await?;
                let mut units = self.select_plugins(paths, &target, &against).await?;
                let mut files = space_files(&target)?;
                let path = IntentPath::Configuration;
                if paths.is_none_or(|paths| paths.contains(&path)) {
                    let renames = renames(&target, &latest);
                    let renamed = self.renamed_original(&target, &renames).await;
                    let renamed =
                        renamed.map_err(|error| content(&path, registration.clone(), error))?;
                    files.extend(renamed.map(|text| (path, FileContent::Held(text))));
                }
                let latest = space_files(&latest)?;
                let baseline = |path: &IntentPath| against.baseline(path);
                units.extend(self.select_files(paths, files, &latest, baseline).await?);
                (units, Some(against.into_followed()))
            }
            RegistrationRef::Node(id) => {
                let latest = node_files(&registry.node_intent(None).await?);
                let target = node_files(&registry.node_intent(Some(id)).await?);
                // The node alone registers its own units, so what is registered is always their
                // baseline.
                let baseline = |path: &IntentPath| latest.get(path).map(FileContent::hash);
                let units = self.select_files(paths, target, &latest, baseline).await?;
                (units, None)
            }
        };
        let selected = units.keys().cloned().collect();
        let mut planned = Vec::new();
        for (path, unit) in units {
            let write = match unit {
                RewindUnit::File(file) => self.file_write(path, file, arguments).await?,
                RewindUnit::Plugin(plugin) => self.plugin_write(plugin, arguments).await?,
            };
            planned.push(write);
        }
        let writes = unblocked(planned, selected)?;
        Ok((writes, followed))
    }

    /// Plan one plugin directory from addresses, reading only the manifests and files that differ.
    ///
    /// Nothing stored is read when the directory already holds the target. Unless
    /// `arguments.overwrite` is true, files with unregistered changes block the write. Whatever
    /// blocks it is found before any file is fetched.
    async fn plugin_write(
        &self,
        plugin: PluginTarget,
        arguments: &RewindArguments,
    ) -> Result<Result<UnitWrite, RewindConflict>, RewindFailure> {
        let directory = self.read_plugin_directory(&plugin.name).await?;
        let path = IntentPath::Plugin(plugin.name);
        let root = path.locate(&self.home);
        let current = directory.value.manifest();
        if directory.exists().then(|| current.hash()) == plugin.target {
            let plan = WritePlan::unchanged();
            return Ok(Ok(UnitWrite { path, plan }));
        }
        let stored = async |tree, registration: RegistrationRef| {
            let manifest = self.stored_manifest(tree, FetchWait::Never).await;
            manifest.map_err(|error| content(&path, registration, error))
        };
        let target = match plugin.target {
            Some(tree) => Some(stored(tree, arguments.registration.clone()).await?),
            None => None,
        };
        let absent = Manifest::default();
        let changed = target.as_ref().unwrap_or(&absent).changes(&current);
        let edits = if arguments.overwrite || changed.is_empty() {
            Vec::new()
        } else {
            let registered = match plugin.registered {
                Some(tree) => stored(tree, plugin.latest.into()).await?,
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
            .map_err(|error| content(&path, arguments.registration.clone(), error))?;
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

    /// Plan one unit that is a single file: write what the target registration holds, or remove
    /// the file when that is none.
    ///
    /// Unless `arguments.overwrite` is true, a draft blocks the write: content that is neither
    /// the latest registration's nor the baseline's. Nothing stored is read unless the file is
    /// to be written.
    async fn file_write(
        &self,
        path: IntentPath,
        file: FileTarget,
        arguments: &RewindArguments,
    ) -> Result<Result<UnitWrite, RewindConflict>, RewindFailure> {
        let FileTarget {
            target,
            registered,
            baseline,
        } = file;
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

    /// Execute `writes` unit by unit, adding each path changed to `written`; the baseline of
    /// each unit written becomes what `followed` holds of it.
    async fn write_back(
        &self,
        registration: RegistrationRef,
        writes: Vec<UnitWrite>,
        followed: Option<&HomeBaselines>,
        cancel: &CancellationToken,
        written: &mut Vec<PathBuf>,
    ) -> Result<Rewound, RewindFailure> {
        let mut result = Rewound {
            registration,
            written: Vec::new(),
            removed: Vec::new(),
            unchanged: Vec::new(),
        };
        for write in writes {
            check_cancelled(cancel)?;
            let effect = write.plan.effect();
            write.plan.execute(written).await?;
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
) -> Result<Vec<UnitWrite>, RewindFailure> {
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
        Err(RewindFailure::Blocked {
            conflicts,
            selected,
        })
    }
}

fn content(path: &IntentPath, registration: RegistrationRef, error: StoredError) -> RewindFailure {
    match error {
        StoredError::Content(cause) => RewindFailure::Unavailable {
            path: path.clone(),
            content: Box::new(ContentUnavailable {
                point: HistoryPoint::Registration(registration),
                cause,
            }),
        },
        StoredError::Store(error) => error.into(),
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
