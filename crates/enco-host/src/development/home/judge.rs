//! Judging each kind of the Space's units in the home, and all of them together.
//!
//! The three kinds differ in what a difference means, and a directory in which of the three it
//! is; everything else is [`Against`]'s. Judging never builds and asks no other node.
use super::{
    Against, Configuration, Development, DevelopmentError, EntryError, Held, Home, HomeFile,
    HomeState, JudgedSpace, Meaning, PluginTables, RegisteredScope, against::instructions_address,
    cache::Build, configuration_meaning, tree::FileTree,
};
use crate::{
    development::stored::manifest,
    store::{Manifest, SourcePath},
};
use enco_core::{
    ConfigGeneration, ContentHash, Instructions, InstructionsFile, IntentPath, PluginName,
};
use enco_kernel::{RegisteredSource, Store};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

/// A registered configuration as a judgement reads it.
fn registered_config(config: &ConfigGeneration) -> Configuration<'_> {
    (config.source, &config.document)
}

/// Judge `config.toml`, which the home at `root` holds usable as `home` or lacks.
///
/// A file whose bytes differ means the same when its document is the registered one, as when
/// only a comment changed.
pub(in crate::development) fn judge_configuration(
    home: Option<Configuration<'_>>,
    against: &Against<'_>,
    root: &Path,
) -> Result<HomeState, DevelopmentError> {
    let path = IntentPath::Configuration;
    let Some((source, document)) = home else {
        return Ok(match against.missing_configuration(root) {
            Some(error) => HomeState::Unusable(error),
            None => HomeState::Behind { failed: None },
        });
    };
    let registered = against.intent().configuration().map(registered_config);
    let held = against.held(&path, Some(source));
    against.present(&path, source, held, || {
        configuration_meaning(document, registered)
    })
}

/// Judge a file of standing instructions, which the home holds usable as `home` or lacks; none
/// when the latest registration holds none of it either.
///
/// The bytes of standing instructions are their meaning, so a text that differs always means
/// something else.
pub(in crate::development) fn judge_instructions(
    file: &InstructionsFile,
    home: Option<&Instructions>,
    against: &Against<'_>,
) -> Result<Option<HomeState>, DevelopmentError> {
    let path = IntentPath::Instructions(file.clone());
    against.file(&path, home.map(instructions_address), || Meaning::Different)
}

/// Whether the file at `file` of a directory is a draft: the home holds `current` of the
/// directory, and the file is neither `baseline`'s nor `latest`'s.
pub(in crate::development) fn drafted(
    file: &SourcePath,
    current: &Manifest,
    baseline: &Manifest,
    latest: &Manifest,
) -> bool {
    Held::of(current.get(file), baseline.get(file), latest.get(file)) == Held::Draft
}

impl Development {
    /// Which of the three the directory at `path` is, where the home holds `current` of it or
    /// lacks it.
    ///
    /// A directory whose every file is the baseline's or the latest registration's holds no
    /// draft: writing the latest stopped halfway there, and following writes the rest. That is
    /// read from the manifests this node holds, and a directory is a draft while one of the two
    /// is not here.
    pub(in crate::development) async fn directory_held(
        &self,
        against: &Against<'_>,
        path: &IntentPath,
        current: Option<&Manifest>,
    ) -> Result<Held, DevelopmentError> {
        let held = against.held(path, current.map(Manifest::hash));
        let (baseline, latest) = (against.baseline(path), against.latest(path));
        // Between two trees that are the same, a directory is that tree or a draft.
        if held != Held::Draft || baseline == latest {
            return Ok(held);
        }
        let (Some(baseline), Some(latest)) = (
            self.held_manifest(baseline).await?,
            self.held_manifest(latest).await?,
        ) else {
            return Ok(Held::Draft);
        };
        let absent = Manifest::default();
        let current = current.unwrap_or(&absent);
        let mut files = [current, &baseline, &latest]
            .into_iter()
            .flat_map(|tree| tree.files().keys());
        let draft = files.any(|file| drafted(file, current, &baseline, &latest));
        Ok(if draft { Held::Draft } else { Held::Baseline })
    }

    /// The manifest of the tree registered under `source`, when this node holds it; that of no
    /// files for no tree.
    pub(in crate::development) async fn held_manifest(
        &self,
        source: Option<ContentHash>,
    ) -> Result<Option<Manifest>, DevelopmentError> {
        let Some(source) = source else {
            return Ok(Some(Manifest::default()));
        };
        let held = self.store.held_blob(&source).await?;
        held.map(|bytes| manifest(source, &bytes).map_err(DevelopmentError::Corrupt))
            .transpose()
    }

    /// Judge every unit of the Space's intent in `read`.
    ///
    /// Unusable entries are facts of the judgement; any other failure stops it.
    pub(in crate::development) async fn judge_space(
        &self,
        read: &Home,
        against: &Against<'_>,
    ) -> Result<JudgedSpace, DevelopmentError> {
        let latest = against.intent();
        let configuration = match HomeFile::usable(read.configuration.as_ref()) {
            Ok(usable) => {
                let home = usable.map(|(file, document)| (file.hash(), document));
                judge_configuration(home, against, &self.home)?
            }
            Err(error) => HomeState::Unusable(error.clone()),
        };
        let (plugins, plugins_unreadable) = match &read.plugins {
            Ok(directories) => (self.judge_directories(directories, against).await?, None),
            Err(error) => (BTreeMap::new(), Some(error.clone())),
        };
        let profiles_unreadable = read.instructions.unlisted.clone();
        let files: BTreeSet<_> = read
            .instructions
            .files
            .keys()
            .chain(latest.instructions.keys())
            .collect();
        let mut instructions = BTreeMap::new();
        for file in files {
            // What the home holds of a profile's file is unknown while `profiles` cannot be
            // listed.
            if profiles_unreadable.is_some() && matches!(file, InstructionsFile::Profile(_)) {
                continue;
            }
            let state = match HomeFile::usable(read.instructions.files.get(file)) {
                Ok(home) => judge_instructions(file, home.map(|(_, text)| text), against)?,
                Err(error) => Some(HomeState::Unusable(error.clone())),
            };
            if let Some(state) = state {
                instructions.insert(file.clone(), state);
            }
        }
        Ok(JudgedSpace {
            configuration,
            plugins_unreadable,
            plugins,
            settings: PluginTables::of(read, latest),
            profiles_unreadable,
            instructions,
        })
    }

    /// Judge each plugin directory that the home holds in `directories` or the latest
    /// registration does.
    async fn judge_directories(
        &self,
        directories: &BTreeMap<PluginName, Result<FileTree, EntryError>>,
        against: &Against<'_>,
    ) -> Result<BTreeMap<PluginName, HomeState>, DevelopmentError> {
        let names: BTreeSet<_> = directories.keys().chain(against.directories()).collect();
        let mut plugins = BTreeMap::new();
        for name in names {
            let state = match directories.get(name).map(Result::as_ref).transpose() {
                Ok(tree) => self.judge_source(name, tree, against).await?.0,
                Err(error) => Some(HomeState::Unusable(error.clone())),
            };
            if let Some(state) = state {
                plugins.insert(name.clone(), state);
            }
        }
        Ok(plugins)
    }

    /// Judge the plugin source directory of `name`, which the home holds as `tree` or lacks;
    /// none when the latest registration holds none of it either.
    ///
    /// Returns the retained build for `(tree, sdk)` beside the state so registration can reuse it.
    pub(in crate::development) async fn judge_source(
        &self,
        name: &PluginName,
        tree: Option<&FileTree>,
        against: &Against<'_>,
    ) -> Result<(Option<HomeState>, Option<Build>), DevelopmentError> {
        let path = IntentPath::Plugin(name.clone());
        let current = tree.map(FileTree::manifest);
        let source = current.as_ref().map(Manifest::hash);
        let held = self
            .directory_held(against, &path, current.as_ref())
            .await?;
        let cached = match source {
            Some(source) => self.store.build(source, self.sdk.hash()).await?,
            None => None,
        };
        let registered = against.intent().plugins.get(name);
        let registered = registered.and_then(|plugin| plugin.code.as_ref());
        let state = against.state(&path, source, held, || match &cached {
            Some(build)
                if registered.is_some_and(|code| code.matches_source_artifact(build.artifact)) =>
            {
                Meaning::Same
            }
            Some(_) => Meaning::Different,
            None => Meaning::Unknown,
        })?;
        Ok((state, cached))
    }

    /// Whether an apply would register a change from `read`, judged against each scope's latest
    /// registered intent.
    ///
    /// It would when nothing stands in its way, neither an entry of the home nor a draft of a
    /// unit another registration changed, and some unit is a draft it registers.
    pub(in crate::development) async fn can_register(
        &self,
        read: &Home,
        scopes: &[RegisteredScope],
    ) -> Result<bool, DevelopmentError> {
        // Only the Space lists its units from directories, which may not be listable.
        let mut listed = true;
        let mut states = Vec::new();
        for scope in scopes {
            match scope {
                RegisteredScope::Space(space) => {
                    let against = self.against(space).await?;
                    let judged = self.judge_space(read, &against).await?;
                    listed &=
                        judged.plugins_unreadable.is_none() && judged.profiles_unreadable.is_none();
                    states.extend(judged.states().cloned());
                }
                RegisteredScope::Node(node) => states.extend(read.node.judge(node).into_values()),
            }
        }
        let blocked = states
            .iter()
            .any(|state| matches!(state, HomeState::Unusable(_) | HomeState::Conflicted { .. }));
        Ok(listed && !blocked && states.iter().any(HomeState::is_registrable))
    }

    /// Whether registered code was built with another SDK than this host's, and no build here
    /// with this host's SDK gave the same bytes.
    ///
    /// The next registration then builds it again. The registration names the SDK, so code
    /// built with this host's SDK on any node is never flagged; a build here only clears it.
    pub(in crate::development) async fn built_with_another_sdk(
        &self,
        code: &RegisteredSource,
    ) -> Result<bool, DevelopmentError> {
        let RegisteredSource::Directory {
            source,
            sdk,
            artifact,
            ..
        } = *code
        else {
            return Ok(false);
        };
        let here = self.sdk.hash();
        if sdk == here {
            return Ok(false);
        }
        let build = self.store.build(source, here).await?;
        Ok(build.is_none_or(|build| build.artifact != artifact))
    }
}
