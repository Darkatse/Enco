//! How a unit in the home stands against what is registered, decided once without building.
//!
//! Filesystem reading lives in `read`. This module turns what was read into [`HomeState`]
//! judgements: the one decision of whether a unit is a draft, the meaning of each kind of unit,
//! and every unit of the Space's intent together. Status, registration, rename inference and
//! history all read these; the node's own units are judged in `node` from the same pieces.
mod read;

use super::{
    Development, DevelopmentError, EntryError, cache::Build, scope::RegisteredScope, tree::FileTree,
};
use enco_core::{
    ConfigGeneration, ContentHash, Instructions, InstructionsFile, PluginName, PluginSettings,
};
use enco_kernel::{RegisteredIntent, RegisteredSource};
pub(super) use read::{Home, HomeEntry, HomeFile, SpaceUnits, read_entry};
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// The state of one unit in the home against what is registered.
///
/// Byte equality and meaning are distinct facts; judging the home never builds source.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum HomeState {
    /// No draft: the home holds what is registered.
    Registered,
    /// Draft: a new file or directory in the home, with nothing registered there.
    Added,
    /// Draft: both the home and the registration hold content, and their bytes differ.
    Modified {
        /// Whether what registration takes from the unit differs too.
        meaning: Meaning,
    },
    /// Draft: the registered file or source directory is absent from the home.
    Removed,
    /// The entry in the home cannot be used as it is.
    Unusable(EntryError),
}

/// How a modified unit's meaning compares with what is registered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Meaning {
    /// The parsed document or retained build matches what is registered, so applying registers
    /// nothing for the unit.
    Same,
    /// What registration takes from the unit differs from what is registered.
    Different,
    /// No retained build with this host's SDK tells yet whether the built code differs.
    Unknown,
}

impl HomeState {
    /// The state of a unit the home holds, usable, as `home`, where a registration holds
    /// `registered` of it or nothing.
    ///
    /// The two are compared as they are given: by address, or by content whose bytes are its
    /// meaning. `meaning` is evaluated only when both exist and differ.
    pub(super) fn present<T: PartialEq>(
        home: T,
        registered: Option<T>,
        meaning: impl FnOnce() -> Meaning,
    ) -> Self {
        match registered {
            None => Self::Added,
            Some(registered) if home == registered => Self::Registered,
            Some(_) => Self::Modified { meaning: meaning() },
        }
    }

    /// Whether an apply has something to register for a unit in this state: its content, or
    /// its removal.
    ///
    /// A source whose built code is not known counts, since only building it tells.
    pub(super) fn is_registrable(&self) -> bool {
        match self {
            Self::Added
            | Self::Removed
            | Self::Modified {
                meaning: Meaning::Different | Meaning::Unknown,
            } => true,
            Self::Registered
            | Self::Modified {
                meaning: Meaning::Same,
            }
            | Self::Unusable(_) => false,
        }
    }

    /// Whether the unit's bytes changed while what registration takes from it did not: an apply
    /// registers nothing for it, and says so.
    pub(super) fn is_text_only(&self) -> bool {
        matches!(
            self,
            Self::Modified {
                meaning: Meaning::Same
            }
        )
    }
}

/// How a plugin's table in `config.toml` compares with the registered settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SettingsComparison {
    /// The table is the registered one.
    Same,
    /// The table differs from the registered one.
    Changed,
    /// `config.toml` or its plugin tables cannot be read; the reason is reported for `config.toml`.
    Unknown,
}

/// How a plugin in the home compares with what is registered.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct HomePlugin {
    /// Its source directory against the registered source; absent when neither holds one, or
    /// while `plugins` cannot be listed.
    pub code: Option<HomeState>,
    /// Its table in `config.toml` against the registered settings.
    pub settings: SettingsComparison,
}

/// The `[plugin.<name>]` tables of the home's `config.toml` and of the registered one, from
/// which any plugin's settings are compared.
///
/// A side is none while its tables cannot be read.
pub(super) struct PluginTables {
    home: Option<BTreeMap<PluginName, PluginSettings>>,
    registered: Option<BTreeMap<PluginName, PluginSettings>>,
}

impl PluginTables {
    fn of(read: &Home, baseline: &RegisteredIntent) -> Self {
        // A plugin table this host cannot read is reported as an invalid table of `config.toml`,
        // so here it only makes the settings comparison unknown.
        let tables = |document| enco_kernel::plugin_settings(document).ok();
        let registered = match baseline.configuration() {
            Some(config) => tables(&config.document),
            None => Some(BTreeMap::new()),
        };
        let home = HomeFile::usable(read.configuration.as_ref())
            .ok()
            .flatten()
            .and_then(|(_, document)| tables(document));
        Self { home, registered }
    }

    /// Compare one plugin's `[plugin.<name>]` table in `config.toml` with its registered one.
    pub(super) fn compare(&self, name: &PluginName) -> SettingsComparison {
        match (&self.home, &self.registered) {
            (Some(home), Some(registered)) if home.get(name) == registered.get(name) => {
                SettingsComparison::Same
            }
            (Some(_), Some(_)) => SettingsComparison::Changed,
            _ => SettingsComparison::Unknown,
        }
    }
}

/// Every unit of the Space's intent in the home, judged against the registered intent.
pub(super) struct JudgedSpace {
    pub configuration: HomeState,
    /// Why `plugins` cannot be listed; no plugin directory is judged then.
    pub plugins_unreadable: Option<EntryError>,
    /// Each source directory that the home holds or a registration does.
    pub plugins: BTreeMap<PluginName, HomeState>,
    pub settings: PluginTables,
    /// Why `profiles` cannot be listed; no profile's file is judged then.
    pub profiles_unreadable: Option<EntryError>,
    /// Each file of standing instructions that the home holds or a registration does.
    pub instructions: BTreeMap<InstructionsFile, HomeState>,
}

impl JudgedSpace {
    /// The state of every unit judged.
    fn states(&self) -> impl Iterator<Item = &HomeState> {
        std::iter::once(&self.configuration)
            .chain(self.plugins.values())
            .chain(self.instructions.values())
    }
}

/// A configuration file as a judgement reads it: the address of its exact bytes, and its
/// document.
pub(super) type Configuration<'a> = (ContentHash, &'a Value);

/// A registered configuration as a judgement reads it.
pub(super) fn registered_config(config: &ConfigGeneration) -> Configuration<'_> {
    (config.source, &config.document)
}

/// Judge a usable configuration file the home holds against the registered one.
///
/// A file whose bytes differ means the same when its document is the registered one, as when
/// only a comment changed.
pub(super) fn judge_configuration(
    home: Configuration<'_>,
    registered: Option<Configuration<'_>>,
) -> HomeState {
    let (source, document) = home;
    HomeState::present(source, registered.map(|(source, _)| source), || {
        if registered.is_some_and(|(_, registered)| registered == document) {
            Meaning::Same
        } else {
            Meaning::Different
        }
    })
}

/// Judge a file of standing instructions, which the home holds usable as `home` or lacks,
/// against its registered text; none when it is in neither.
///
/// The bytes of standing instructions are their meaning, so a text that differs always means
/// something else.
pub(super) fn judge_instructions(
    home: Option<&Instructions>,
    registered: Option<&Instructions>,
) -> Option<HomeState> {
    match home {
        Some(text) => Some(HomeState::present(text, registered, || Meaning::Different)),
        None => registered.map(|_| HomeState::Removed),
    }
}

/// The plugins whose registered source directory the home lacks, where `holds` tells whether it
/// holds a directory of a name: each is a removed draft.
pub(super) fn removed_sources(
    baseline: &RegisteredIntent,
    holds: impl Fn(&PluginName) -> bool,
) -> impl Iterator<Item = &PluginName> {
    baseline
        .plugins
        .iter()
        .filter(move |(name, plugin)| plugin.source().is_some() && !holds(name))
        .map(|(name, _)| name)
}

impl Development {
    /// Judge every unit of the Space's intent in `read` against `baseline`.
    ///
    /// Unusable entries are facts of the judgement; any other failure stops it.
    pub(super) async fn judge_space(
        &self,
        read: &Home,
        baseline: &RegisteredIntent,
    ) -> Result<JudgedSpace, DevelopmentError> {
        let configuration = match read.usable_configuration(&self.home) {
            Ok((file, document)) => {
                let registered = baseline.configuration().map(registered_config);
                judge_configuration((file.hash(), document), registered)
            }
            Err(error) => HomeState::Unusable(error),
        };
        let (plugins, plugins_unreadable) = match &read.plugins {
            Ok(directories) => {
                let mut plugins = BTreeMap::new();
                for (name, tree) in directories {
                    let state = match tree {
                        Ok(tree) => {
                            let registered = baseline.plugins.get(name);
                            let code = registered.and_then(|plugin| plugin.code.as_ref());
                            let (state, _) = self.judge_source(tree, code).await?;
                            state
                        }
                        Err(error) => HomeState::Unusable(error.clone()),
                    };
                    plugins.insert(name.clone(), state);
                }
                let removed = removed_sources(baseline, |name| directories.contains_key(name));
                plugins.extend(removed.map(|name| (name.clone(), HomeState::Removed)));
                (plugins, None)
            }
            Err(error) => (BTreeMap::new(), Some(error.clone())),
        };
        let profiles_unreadable = read.instructions.unlisted.clone();
        let files: BTreeSet<_> = read
            .instructions
            .files
            .keys()
            .chain(baseline.instructions.keys())
            .collect();
        let mut instructions = BTreeMap::new();
        for file in files {
            // What the home holds of a profile's file is unknown while `profiles` cannot be
            // listed.
            if profiles_unreadable.is_some() && matches!(file, InstructionsFile::Profile(_)) {
                continue;
            }
            let registered = baseline.instructions.get(file).map(|held| &held.text);
            let state = match HomeFile::usable(read.instructions.files.get(file)) {
                Ok(home) => judge_instructions(home.map(|(_, text)| text), registered),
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
            settings: PluginTables::of(read, baseline),
            profiles_unreadable,
            instructions,
        })
    }

    /// Judge a plugin source directory holding `tree` against its `registered` source.
    ///
    /// Returns the retained build for `(tree, sdk)` beside the state so registration can reuse it.
    pub(super) async fn judge_source(
        &self,
        tree: &FileTree,
        registered: Option<&RegisteredSource>,
    ) -> Result<(HomeState, Option<Build>), DevelopmentError> {
        let source = tree.hash();
        let cached = self.store.build(source, self.sdk.hash()).await?;
        let state = HomeState::present(
            source,
            registered.and_then(RegisteredSource::source),
            || match &cached {
                Some(build)
                    if registered
                        .is_some_and(|code| code.matches_source_artifact(build.artifact)) =>
                {
                    Meaning::Same
                }
                Some(_) => Meaning::Different,
                None => Meaning::Unknown,
            },
        );
        Ok((state, cached))
    }

    /// Whether an apply would register a change from `read`, judged against each scope's latest
    /// registered intent.
    ///
    /// It would when no entry of the home stands in its way and some unit is a draft it
    /// registers.
    pub(super) async fn can_register(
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
                    let judged = self.judge_space(read, space).await?;
                    listed &=
                        judged.plugins_unreadable.is_none() && judged.profiles_unreadable.is_none();
                    states.extend(judged.states().cloned());
                }
                RegisteredScope::Node(node) => states.extend(read.node.judge(node).into_values()),
            }
        }
        let usable = !states
            .iter()
            .any(|state| matches!(state, HomeState::Unusable(_)));
        Ok(listed && usable && states.iter().any(HomeState::is_registrable))
    }

    /// Whether registered code was built with another SDK than this host's, and no build here
    /// with this host's SDK gave the same bytes.
    ///
    /// The next registration then builds it again. The registration names the SDK, so code
    /// built with this host's SDK on any node is never flagged; a build here only clears it.
    pub(super) async fn built_with_another_sdk(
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
