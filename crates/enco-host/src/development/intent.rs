//! Preparing the Space's registration from the units an apply read: what changed in them since
//! the latest registration.
//!
//! The units are compared first, and the sources that changed are built afterwards, with the
//! variables this node's processes get once the registration stands.
//!
//! Only the registry decides whether to accept what is prepared here.
use super::{
    ApplyFailure, BuildError, BuildResult, Development, HomeState, HostFault, Meaning,
    UnitConflict,
    cache::Build,
    check_cancelled,
    home::{Against, SpaceUnits, judge_configuration},
    instructions,
    tree::FileTree,
};
use crate::environment::ChildEnvironment;
use enco_core::{
    Configuration, ContentHash, FileChange, InstructionsChanges, IntentPath, PluginName,
    SourceDirectory,
};
use enco_kernel::{ArtifactSource, Environment, RegisteredIntent, RegisteredPlugin, StoreError};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
use tokio_util::sync::CancellationToken;

#[derive(Default)]
pub(super) struct Prepared {
    pub configuration: Option<ConfigurationInput>,
    pub plugins: BTreeMap<PluginName, Change>,
    pub instructions: InstructionsChanges,
    pub builds: Vec<BuildResult>,
    pub text_only: Vec<IntentPath>,
}

/// A configuration file of the home that registration can take.
pub(super) struct ConfigurationInput {
    /// The exact file, kept in the store for history and rewind.
    pub bytes: Vec<u8>,
    /// What is registered of it.
    pub content: Configuration,
}

/// File intent and the content offered to the registry are one prepared change.
pub(super) enum Change {
    Code {
        artifact: ArtifactSource,
        /// Content address of the SDK the artifact was built with.
        sdk: ContentHash,
        tree: FileTree,
    },
    Factory,
    Remove,
    Rename(PluginName),
}

/// What the home holds of the Space's intent beyond what is registered, compared and not yet
/// built.
pub(super) struct Unbuilt {
    /// The changes that need no build.
    prepared: Prepared,
    /// The plugin directories to build.
    sources: Vec<ChangedSource>,
}

/// A plugin directory that the home or the latest registration holds, judged.
struct JudgedSource {
    /// The directory's files, when the home holds it.
    tree: Option<FileTree>,
    state: HomeState,
    /// The retained build of these files with this host's SDK, when there is one.
    cached: Option<Build>,
}

/// A plugin directory whose files differ from the registered source, or whose registered code
/// was built with another SDK than this host's.
struct ChangedSource {
    name: PluginName,
    /// The source directory registered under the name, when there is one.
    registered: Option<SourceDirectory>,
    tree: FileTree,
    /// The retained build of these files with this host's SDK, when there is one.
    cached: Option<Build>,
}

impl Unbuilt {
    /// The `config.toml` the registration brings; none when it leaves the registered one.
    pub fn configuration(&self) -> Option<&Configuration> {
        let brought = self.prepared.configuration.as_ref();
        brought.map(|input| &input.content)
    }
}

impl Prepared {
    fn source(
        &mut self,
        name: PluginName,
        built: super::build::Built,
        registered: Option<SourceDirectory>,
    ) {
        let changed =
            registered.is_none_or(|directory| directory.artifact != built.artifact.hash());
        let tree = registered.map(|directory| directory.tree);
        let state = HomeState::present(built.tree.hash(), tree, || {
            if changed {
                Meaning::Different
            } else {
                Meaning::Same
            }
        });
        if state.is_text_only() {
            self.text_only.push(IntentPath::Plugin(name.clone()));
        }
        let (artifact, sdk, tree, result) = built.result(name.clone(), changed);
        if changed {
            self.plugins.insert(
                name,
                Change::Code {
                    artifact,
                    sdk,
                    tree,
                },
            );
        }
        self.builds.push(result);
    }

    pub fn changed(&self) -> bool {
        self.configuration.is_some() || !self.plugins.is_empty() || !self.instructions.is_empty()
    }

    /// The units this registration gives content to or removes: what it leaves registered of
    /// them is what the home gave.
    pub fn units(&self) -> Vec<IntentPath> {
        let configuration = self.configuration.as_ref();
        let configuration = configuration.map(|_| IntentPath::Configuration);
        let plugins = self
            .plugins
            .iter()
            .filter_map(|(name, change)| match change {
                Change::Code { .. } | Change::Factory | Change::Remove => {
                    Some(IntentPath::Plugin(name.clone()))
                }
                // A rename takes no content from the home; the directory follows the name.
                Change::Rename(_) => None,
            });
        let instructions = self.instructions.keys();
        let instructions = instructions.map(|file| IntentPath::Instructions(file.clone()));
        configuration
            .into_iter()
            .chain(plugins)
            .chain(instructions)
            .collect()
    }
}

impl Development {
    /// What registering `units` changes in the Space's intent beyond the latest registration,
    /// with the sources that have to be built first.
    ///
    /// Nothing is built here. A draft of a unit that another registration changed since the
    /// home followed it stops the registration, whatever else changed. The registry owns
    /// validation and settings changes.
    pub(super) async fn space_changes(
        &self,
        units: SpaceUnits,
        against: &Against<'_>,
        cancel: &CancellationToken,
    ) -> Result<Unbuilt, ApplyFailure> {
        check_cancelled(cancel)?;
        let latest = against.intent();
        let home = units.configuration.as_ref().map(|home| &home.content);
        let configuration = judge_configuration(home, against, &self.home)?;
        let directories = self.judge_sources(units.plugins, against).await?;
        let instructions = instructions::judge(&units.instructions, against)?;
        let plugins = directories.iter();
        let plugins = plugins.map(|(name, held)| (IntentPath::Plugin(name.clone()), &held.state));
        let files = instructions.iter();
        let files = files.map(|(file, state)| (IntentPath::Instructions(file.clone()), state));
        let conflicts: Vec<_> = std::iter::once((IntentPath::Configuration, &configuration))
            .chain(plugins)
            .chain(files)
            .filter_map(|(path, state)| {
                let HomeState::Conflicted { changed_by } = state else {
                    return None;
                };
                let changed_by = changed_by.clone();
                Some(UnitConflict { path, changed_by })
            })
            .collect();
        if !conflicts.is_empty() {
            return Err(ApplyFailure::Conflicted {
                conflicts,
                latest: latest.accepted()?.id,
            });
        }
        // A rename shows as one directory removed and another added.
        let named = |state: HomeState| -> Vec<_> {
            let held = directories.iter();
            let held = held.filter(|(_, directory)| directory.state == state);
            held.map(|(name, _)| name.clone()).collect()
        };
        let (missing, added) = (named(HomeState::Removed), named(HomeState::Added));
        if !missing.is_empty() && !added.is_empty() {
            return Err(ApplyFailure::AmbiguousRename {
                missing,
                added,
                latest: latest.accepted()?.id,
            });
        }
        self.sdk.write(&self.home).await?;
        let mut prepared = Prepared::default();
        if configuration.is_registrable() {
            prepared.configuration = units.configuration;
        } else if configuration.is_text_only() {
            prepared.text_only.push(IntentPath::Configuration);
        }
        for (file, state) in instructions {
            if state.is_registrable() {
                let text = units.instructions.get(&file).cloned();
                prepared
                    .instructions
                    .insert(file, FileChange::leaving(text));
            }
        }
        // A plugin whose directory the home removed is removed, unless this host reserves its
        // name: it then follows the host.
        for name in missing {
            let plugin = latest.plugins.get(&name);
            let change = if plugin.is_some_and(|plugin| plugin.factory.is_some()) {
                Change::Factory
            } else {
                Change::Remove
            };
            prepared.plugins.insert(name, change);
        }
        // A name this host reserves that no registration has given code follows the host,
        // unless a directory of the home takes it over.
        for (name, plugin) in &latest.plugins {
            let taken = directories.get(name);
            let taken = taken.is_some_and(|directory| directory.tree.is_some());
            if plugin.unregistered_factory() && !taken {
                prepared.plugins.insert(name.clone(), Change::Factory);
            }
        }
        let sources = self.sources_to_build(directories, latest).await?;
        Ok(Unbuilt { prepared, sources })
    }

    /// Judge each plugin directory that the home holds in `trees` or the latest registration
    /// does.
    async fn judge_sources(
        &self,
        mut trees: BTreeMap<PluginName, FileTree>,
        against: &Against<'_>,
    ) -> Result<BTreeMap<PluginName, JudgedSource>, HostFault> {
        let names = trees.keys().chain(against.directories());
        let names: BTreeSet<PluginName> = names.cloned().collect();
        let mut directories = BTreeMap::new();
        for name in names {
            let tree = trees.remove(&name);
            let (state, cached) = self.judge_source(&name, tree.as_ref(), against).await?;
            if let Some(state) = state {
                let judged = JudgedSource {
                    tree,
                    state,
                    cached,
                };
                directories.insert(name, judged);
            }
        }
        Ok(directories)
    }

    /// The directories among `directories` to build: those of the home whose files changed, or
    /// whose registered code was built with another SDK than this host's.
    async fn sources_to_build(
        &self,
        directories: BTreeMap<PluginName, JudgedSource>,
        latest: &RegisteredIntent,
    ) -> Result<Vec<ChangedSource>, StoreError> {
        let mut sources = Vec::new();
        for (name, directory) in directories {
            let JudgedSource {
                tree: Some(tree),
                state,
                cached,
            } = directory
            else {
                continue;
            };
            let registered = latest.plugins.get(&name);
            let registered = registered.and_then(RegisteredPlugin::directory);
            // Files that are the registered ones are built again only when the registered code
            // came from another SDK.
            let another_sdk = match registered {
                Some(registered) if state == HomeState::Registered => {
                    self.built_with_another_sdk(registered).await?
                }
                _ => false,
            };
            if matches!(state, HomeState::Added | HomeState::Modified { .. }) || another_sdk {
                sources.push(ChangedSource {
                    name,
                    registered: registered.copied(),
                    tree,
                    cached,
                });
            }
        }
        Ok(sources)
    }

    /// Build each source of `unbuilt`, and give the complete change.
    ///
    /// The builds get `environment`, the variables this node's processes get once the
    /// registration stands, and the secrets open now. Fails with every plugin that did not
    /// build.
    pub(super) async fn build_changed(
        &self,
        unbuilt: Unbuilt,
        environment: Arc<Environment>,
        cancel: &CancellationToken,
    ) -> Result<Prepared, ApplyFailure> {
        let Unbuilt {
            mut prepared,
            sources,
        } = unbuilt;
        let environment =
            ChildEnvironment::new(self.home.clone(), environment, self.secrets.current());
        let mut failures = BTreeMap::new();
        for source in sources {
            check_cancelled(cancel)?;
            let ChangedSource {
                name,
                registered,
                tree,
                cached,
            } = source;
            let artifact = registered.map(|directory| directory.artifact);
            let built = self
                .build(&name, tree, cached, artifact, &environment, cancel)
                .await;
            match built {
                Ok(built) => prepared.source(name, built, registered),
                Err(BuildError::Plugin(failure)) => drop(failures.insert(name, failure)),
                Err(BuildError::Common(error)) => return Err(error.into()),
            }
        }
        if failures.is_empty() {
            Ok(prepared)
        } else {
            Err(ApplyFailure::BuildsFailed(failures))
        }
    }
}
