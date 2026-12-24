//! Keeping the Space's units in the home in step with the latest accepted registration.
//!
//! A plugin's directory goes where its name goes, whatever it holds. A unit without a draft then
//! follows: it is written with the plans of a rewind, toward the latest registration, and its
//! baseline advances once it is written. A draft and everything under `node/` are not written
//! to. Which of these a unit is, is [`Held`]'s to say.
use super::{
    CommonError, ContentFailure, Development, EntryError, HostFault, check_cancelled,
    error::io,
    home::{Against, Held},
    rewind::UnitWrite,
    scope::space_files,
    stored::{FileContent, StoredError},
    tree::{WriteConflict, WritePlan},
    until_cancelled,
};
use crate::following::Following;
use enco_core::{ContentHash, IntentPath, PluginName};
use enco_kernel::{FetchWait, RegisteredIntent, Registry, Store};
use serde::Serialize;
use std::{collections::BTreeMap, sync::Arc};
use tokio_util::sync::CancellationToken;

/// Why home following could not write the latest registration's content to one unit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FollowFailure {
    /// The registered content could not be read.
    Content {
        /// Why it could not.
        cause: ContentFailure,
    },
    /// The unit's entry in the home could not be written.
    Entry {
        /// The entry, and what is wrong with it.
        error: EntryError,
    },
    /// Entries of the directory that the write does not own stand in its way.
    Conflicts {
        /// What stands in the way.
        conflicts: Vec<WriteConflict>,
    },
}

/// What one pass writes, and why a unit that has yet to follow cannot be written.
#[derive(Default)]
struct Plan {
    writes: Vec<UnitWrite>,
    failures: BTreeMap<IntentPath, FollowFailure>,
}

impl Development {
    /// Have the home follow each registration the store applies, until shutdown.
    pub fn follow(self: Arc<Self>, registry: Arc<Registry>) -> Following {
        let mut applied = self.store.applied();
        Following::start(|stop| async move {
            loop {
                // The first turn takes up anything applied since startup opened the home.
                applied.borrow_and_update();
                match self.follow_applied(&registry, &stop).await {
                    Ok(()) => {}
                    Err(CommonError::Cancelled) => return,
                    Err(error) => {
                        tracing::warn!(%error, "the home did not follow the latest registration");
                    }
                }
                tokio::select! {
                    () = stop.cancelled() => return,
                    changed = applied.changed() => if changed.is_err() { return },
                }
            }
        })
    }

    /// One pass of home following, which takes its turn with apply, rewind and rename.
    ///
    /// It is planned once before its turn, and that plan dropped: what the other members have
    /// to give is fetched then, so the pass finds it on this node, and no operation waits its
    /// turn behind another node.
    async fn follow_applied(
        &self,
        registry: &Registry,
        stop: &CancellationToken,
    ) -> Result<(), CommonError> {
        let latest = registry.registered_intent(None).await?;
        let against = self.against(&latest).await?;
        self.plan_follow(&against, FetchWait::Never, stop).await?;
        let _operation = self.operation.lock().await;
        self.follow_home(registry, FetchWait::Never, stop).await
    }

    /// Write what the latest registration holds to every unit of the Space's intent that has
    /// yet to follow, and advance the baseline of each unit written.
    ///
    /// Callers hold `self.operation`. What keeps one unit behind is kept for the status and
    /// does not fail the pass. `wait` says whether a member this node does not reach is waited
    /// for. Cancelled while it reads, the pass ends at once; while it writes, before the next
    /// unit.
    pub(super) async fn follow_home(
        &self,
        registry: &Registry,
        wait: FetchWait,
        cancel: &CancellationToken,
    ) -> Result<(), CommonError> {
        let latest = registry.registered_intent(None).await?;
        let registration = latest.accepted()?.id;
        self.follow_renames(&latest).await?;
        let against = self.against(&latest).await?;
        let Plan {
            writes,
            mut failures,
        } = self.plan_follow(&against, wait, cancel).await?;
        let mut written = Vec::new();
        for UnitWrite { path, plan } in writes {
            check_cancelled(cancel)?;
            match plan.execute(&mut written).await {
                Ok(()) => {
                    let baseline = vec![(path.clone(), against.followed(&path))];
                    self.store.set_home_baselines(baseline).await?;
                }
                Err(error) => {
                    failures.insert(path, FollowFailure::Entry { error });
                }
            }
        }
        *self
            .follow_failures
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = failures;
        self.tried.send_replace(Some(registration));
        Ok(())
    }

    /// Plan the write of each unit that has yet to follow; nothing in the home changes.
    async fn plan_follow(
        &self,
        against: &Against<'_>,
        wait: FetchWait,
        cancel: &CancellationToken,
    ) -> Result<Plan, CommonError> {
        let mut files = space_files(against.intent())?;
        let mut plan = Plan::default();
        for path in against.units() {
            let target = files.remove(path);
            let planned = until_cancelled(cancel, self.plan_unit(against, path, target, wait));
            match planned.await?? {
                Ok(Some(write)) => {
                    let path = path.clone();
                    plan.writes.push(UnitWrite { path, plan: write });
                }
                Ok(None) => {}
                Err(failure) => {
                    plan.failures.insert(path.clone(), failure);
                }
            }
        }
        Ok(plan)
    }

    /// The write that has the unit at `path` follow, where the latest registration holds
    /// `target` of a unit that is one file.
    ///
    /// None for a unit nothing is written to: it holds a draft, or its entry cannot be read,
    /// which the status says. A unit that already holds the latest registration's content gets
    /// an empty write while its baseline is not that content yet, so that the pass records it.
    /// A unit whose content cannot be read, or whose directory has entries in the way, gives why
    /// it stays behind; a failure of anything else fails the pass.
    async fn plan_unit(
        &self,
        against: &Against<'_>,
        path: &IntentPath,
        target: Option<FileContent>,
        wait: FetchWait,
    ) -> Result<Result<Option<WritePlan>, FollowFailure>, HostFault> {
        let unchanged = || (!against.is_followed(path)).then(WritePlan::unchanged);
        let stored = |error: StoredError| match error {
            StoredError::Content(cause) => Ok(Err(FollowFailure::Content { cause })),
            StoredError::Store(error) => Err(HostFault::Store(error)),
        };
        let IntentPath::Plugin(name) = path else {
            let Ok(current) = self.read_home_file(path).await else {
                return Ok(Ok(None));
            };
            let current = current.as_deref().map(ContentHash::of);
            return match against.held(path, current) {
                Held::Draft => Ok(Ok(None)),
                Held::Latest => Ok(Ok(unchanged())),
                Held::Baseline => match self.file_plan(path, target, wait).await {
                    Ok(plan) => Ok(Ok(Some(plan))),
                    Err(error) => stored(error),
                },
            };
        };
        let directory = match self.read_plugin_directory(name).await {
            Ok(directory) => directory,
            Err(_) => return Ok(Ok(None)),
        };
        let current = directory.exists().then(|| directory.value.manifest());
        let held = match self.directory_held(against, path, current.as_ref()).await {
            Ok(held) => held,
            Err(HostFault::Corrupt(reason)) => {
                return Ok(Err(FollowFailure::Content {
                    cause: ContentFailure::Corrupt { reason },
                }));
            }
            Err(error) => return Err(error),
        };
        match held {
            Held::Draft => Ok(Ok(None)),
            Held::Latest => Ok(Ok(unchanged())),
            Held::Baseline => {
                let target = match against.latest(path) {
                    Some(tree) => match self.stored_manifest(tree, wait).await {
                        Ok(manifest) => Some(manifest),
                        Err(error) => return stored(error),
                    },
                    None => None,
                };
                match self
                    .directory_plan(directory, target.as_ref(), Vec::new(), wait)
                    .await
                {
                    Ok(Ok(plan)) => Ok(Ok(Some(plan))),
                    Ok(Err(conflicts)) => Ok(Err(FollowFailure::Conflicts { conflicts })),
                    Err(error) => stored(error),
                }
            }
        }
    }

    /// Move each plugin directory to the name the latest registration holds its plugin under,
    /// with its draft and the entries it ignores.
    ///
    /// The baseline says under which name the home last followed a plugin. A directory that
    /// cannot move, as when the home holds something at the new name, is left to the pass, which
    /// follows path by path.
    async fn follow_renames(&self, latest: &RegisteredIntent) -> Result<(), CommonError> {
        for (path, entry) in self.store.home_baselines().await? {
            let IntentPath::Plugin(name) = path else {
                continue;
            };
            let renamed = entry.plugin.and_then(|id| latest.plugin_by_id(id));
            let renamed =
                renamed.filter(|(to, plugin)| **to != name && plugin.directory().is_some());
            let Some((to, _)) = renamed else {
                continue;
            };
            let source = IntentPath::Plugin(name.clone()).locate(&self.home);
            let destination = IntentPath::Plugin(to.clone()).locate(&self.home);
            let vacant = self.vacant(to).await.unwrap_or(false);
            if vacant && tokio::fs::rename(source, destination).await.is_ok() {
                self.store.rename_home_baseline(name, to.clone()).await?;
            }
        }
        Ok(())
    }

    /// Whether the home holds nothing where the source directory of the plugin `name` belongs.
    pub(super) async fn vacant(&self, name: &PluginName) -> Result<bool, EntryError> {
        let path = IntentPath::Plugin(name.clone()).locate(&self.home);
        // Links are not followed: a dangling one still occupies the path.
        match tokio::fs::symlink_metadata(&path).await {
            Ok(_) => Ok(false),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(true),
            Err(error) => Err(io(&path, &error)),
        }
    }
}
