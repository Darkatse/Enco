//! What the home holds, read once and without the registry, and how each part of it compares
//! with what is registered, decided without building.
//!
//! Status shows an entry that cannot be used as it is; an apply registers nothing while there
//! is one.
use super::{
    Development, DevelopmentError, EntryError, InstructionsUnit,
    cache::Build,
    instructions::HomeInstructions,
    intent::ConfigurationInput,
    node::{HomeNode, NodeUnits},
    tree::FileTree,
};
use enco_core::{
    ConfigGeneration, ContentHash, Instructions, InstructionsFile, IntentPath, PluginName,
};
use enco_kernel::{RegisteredIntent, RegisteredSource};
use serde::Serialize;
use std::collections::BTreeMap;

/// What the home holds of every unit of intent, read once: each entry's content, or why the
/// entry cannot be used as it is.
pub(super) struct Home {
    /// `config.toml`.
    pub configuration: Result<ConfigurationInput, EntryError>,
    /// Each plugin directory with its files, or why `plugins` cannot be listed.
    pub plugins: Result<BTreeMap<PluginName, Result<FileTree, EntryError>>, EntryError>,
    /// The files of standing instructions.
    pub instructions: HomeInstructions,
    /// The units of the node's own intent.
    pub node: HomeNode,
}

/// A home every unit of which can be used as it is: what an apply registers from.
pub(super) struct Units {
    /// The units of the Space's intent.
    pub space: SpaceUnits,
    /// The units of the node's own intent.
    pub node: NodeUnits,
}

/// The Space's units in the home, each of which can be used as it is.
pub(super) struct SpaceUnits {
    pub configuration: ConfigurationInput,
    pub plugins: BTreeMap<PluginName, FileTree>,
    pub instructions: BTreeMap<InstructionsFile, Instructions>,
}

impl Home {
    /// Every unit, when each entry can be used as it is; else every entry that cannot.
    pub fn units(self) -> Result<Units, Vec<EntryError>> {
        let mut unusable = Vec::new();
        let configuration = usable(self.configuration, &mut unusable);
        let plugins = usable(self.plugins, &mut unusable).map(|directories| {
            let usable = |(name, tree)| Some((name, usable(tree, &mut unusable)?));
            directories.into_iter().filter_map(usable).collect()
        });
        let instructions = self.instructions.texts();
        let node = self.node.units();
        match (configuration, plugins, instructions, node) {
            (Some(configuration), Some(plugins), Ok(instructions), Ok(node))
                if unusable.is_empty() =>
            {
                Ok(Units {
                    space: SpaceUnits {
                        configuration,
                        plugins,
                        instructions,
                    },
                    node,
                })
            }
            (_, _, instructions, node) => {
                unusable.extend(instructions.err().into_iter().flatten());
                unusable.extend(node.err().into_iter().flatten());
                Err(unusable)
            }
        }
    }
}

/// The entry, when it can be used as it is; else why it cannot joins `unusable`.
fn usable<T>(entry: Result<T, EntryError>, unusable: &mut Vec<EntryError>) -> Option<T> {
    entry.map_err(|error| unusable.push(error)).ok()
}

/// How `config.toml`, a plugin directory or a file of standing instructions in the home
/// compares with what is registered.
///
/// Byte equality and meaning are distinct facts; reading a comparison never builds source.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum HomeComparison {
    /// The bytes are the registered ones.
    Same,
    /// The bytes differ but mean the same, as when only a comment changed; registering them
    /// registers nothing.
    TextOnly,
    /// The bytes differ, and so does what they mean.
    Changed,
    /// The bytes differ, and no build tells yet whether the code does.
    Unbuilt,
    /// The registered directory or file is gone from the home.
    Removed,
    /// There is no directory and no registered source.
    Absent,
    /// The directory or file cannot be used as it is.
    Unreadable(EntryError),
}

impl HomeComparison {
    /// Known meaning is supplied by parsing configuration or by an existing build record.
    pub(super) fn between(
        current: Option<ContentHash>,
        registered: Option<ContentHash>,
        same_meaning: Option<bool>,
    ) -> Self {
        match (current, registered) {
            (None, None) => Self::Absent,
            (current, registered) if current == registered => Self::Same,
            (None, Some(_)) => Self::Removed,
            (Some(_), _) => match same_meaning {
                Some(true) => Self::TextOnly,
                Some(false) => Self::Changed,
                None => Self::Unbuilt,
            },
        }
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

impl ConfigurationInput {
    /// How this file compares with the registered one, given as the address of its exact bytes
    /// and its document.
    pub(super) fn comparison(
        &self,
        registered: Option<(ContentHash, &serde_json::Value)>,
    ) -> HomeComparison {
        HomeComparison::between(
            Some(ContentHash::of(&self.bytes)),
            registered.map(|(source, _)| source),
            Some(registered.is_some_and(|(_, document)| *document == self.document)),
        )
    }
}

/// A registered configuration as a comparison reads it.
pub(super) fn registered(config: &ConfigGeneration) -> (ContentHash, &serde_json::Value) {
    (config.source, &config.document)
}

/// How a plugin in the home compares with what is registered.
#[derive(Serialize)]
pub struct HomePlugin {
    /// Its source directory against the registered source.
    pub code: HomeComparison,
    /// Its table in `config.toml` against the registered settings.
    pub settings: SettingsComparison,
}

pub(super) struct HomeStatus {
    pub configuration: HomeComparison,
    pub plugins: Result<BTreeMap<PluginName, HomePlugin>, EntryError>,
    pub instructions: BTreeMap<InstructionsFile, InstructionsUnit>,
    /// Why `profiles` cannot be listed, when it cannot.
    pub profiles_unreadable: Option<EntryError>,
}

/// How a plugin directory's files stand against the registered source, as far as the builds
/// the store retains tell.
pub(super) struct SourceStanding {
    pub comparison: HomeComparison,
    /// The retained build of these files with this host's SDK, when there is one.
    pub cached: Option<Build>,
    /// Whether the registered code has no build with this host's SDK that produced it.
    pub earlier_sdk: bool,
}

impl Development {
    /// Read every unit of intent in the home. An entry that cannot be used as it is is a fact
    /// of what is read; any other failure stops the reading.
    pub(super) async fn read_home(&self) -> Result<Home, DevelopmentError> {
        let plugins = match self.directories().await {
            Ok(names) => {
                let mut directories = BTreeMap::new();
                for name in names {
                    let location = IntentPath::Plugin(name.clone()).locate(&self.home);
                    let tree = match FileTree::read(&location).await {
                        Ok(tree) => Ok(tree),
                        Err(DevelopmentError::Entry(error)) => Err(error),
                        Err(error) => return Err(error),
                    };
                    directories.insert(name, tree);
                }
                Ok(directories)
            }
            Err(error) => Err(error),
        };
        Ok(Home {
            configuration: self.configuration().await,
            plugins,
            instructions: self.instructions().await,
            node: self.node_home().await,
        })
    }

    /// Read every unit of intent in the home as an apply registers from it.
    ///
    /// Fails with every entry that cannot be used as it is, before anything is compared, built
    /// or registered.
    pub(super) async fn units(&self) -> Result<Units, DevelopmentError> {
        self.read_home().await?.units().map_err(|unusable| {
            DevelopmentError::Preparation(unusable.into_iter().map(Into::into).collect())
        })
    }

    /// Compare the Space's units in `home` with registered intent. Unusable entries are facts
    /// of the comparison; any other failure stops it.
    pub(super) async fn compare(
        &self,
        home: &Home,
        baseline: &RegisteredIntent,
    ) -> Result<HomeStatus, DevelopmentError> {
        let configuration = match &home.configuration {
            Ok(config) => config.comparison(baseline.configuration().map(registered)),
            Err(error) => HomeComparison::Unreadable(error.clone()),
        };
        // A plugin table this host cannot read is reported as an invalid table of `config.toml`,
        // so here it only makes the settings comparison unknown.
        let tables = |document| enco_kernel::plugin_settings(document).ok();
        let registered_settings = match baseline.configuration() {
            Some(config) => tables(&config.document),
            None => Some(BTreeMap::new()),
        };
        let current_settings = home
            .configuration
            .as_ref()
            .ok()
            .and_then(|config| tables(&config.document));
        let instructions = home.instructions.compare(&baseline.instructions);
        let profiles_unreadable = home.instructions.unlisted.clone();
        let directories = match &home.plugins {
            Ok(directories) => directories,
            Err(error) => {
                return Ok(HomeStatus {
                    configuration,
                    plugins: Err(error.clone()),
                    instructions,
                    profiles_unreadable,
                });
            }
        };
        let mut plugins = BTreeMap::new();
        for name in baseline.plugins.keys().chain(directories.keys()) {
            if plugins.contains_key(name) {
                continue;
            }
            let registered = baseline
                .plugins
                .get(name)
                .and_then(|plugin| plugin.code.as_ref());
            let code = match directories.get(name) {
                Some(Ok(tree)) => self.source_standing(tree, registered).await?.comparison,
                Some(Err(error)) => HomeComparison::Unreadable(error.clone()),
                None => HomeComparison::between(
                    None,
                    registered.and_then(RegisteredSource::source),
                    None,
                ),
            };
            let settings = match (&current_settings, &registered_settings) {
                (Some(current), Some(registered)) if current.get(name) == registered.get(name) => {
                    SettingsComparison::Same
                }
                (Some(_), Some(_)) => SettingsComparison::Changed,
                _ => SettingsComparison::Unknown,
            };
            plugins.insert(name.clone(), HomePlugin { code, settings });
        }
        Ok(HomeStatus {
            configuration,
            plugins: Ok(plugins),
            instructions,
            profiles_unreadable,
        })
    }

    /// How a plugin directory holding `tree` stands against its `registered` source.
    pub(super) async fn source_standing(
        &self,
        tree: &FileTree,
        registered: Option<&RegisteredSource>,
    ) -> Result<SourceStanding, DevelopmentError> {
        let source = tree.hash();
        let cached = self.store.build(source, self.sdk.hash()).await?;
        let earlier_sdk = match registered {
            Some(code) => self.built_with_earlier_sdk(code).await?,
            None => false,
        };
        let same_meaning = cached.as_ref().map(|build| {
            registered.is_some_and(|code| code.matches_source_artifact(build.artifact))
        });
        let comparison = HomeComparison::between(
            Some(source),
            registered.and_then(RegisteredSource::source),
            same_meaning,
        );
        Ok(SourceStanding {
            comparison,
            cached,
            earlier_sdk,
        })
    }

    /// Whether a registered source has no build for this host's SDK that produced its code;
    /// the next registration then rebuilds it.
    pub(super) async fn built_with_earlier_sdk(
        &self,
        code: &RegisteredSource,
    ) -> Result<bool, DevelopmentError> {
        let Some(source) = code.source() else {
            return Ok(false);
        };
        let build = self.store.build(source, self.sdk.hash()).await?;
        Ok(build.is_none_or(|build| !code.matches_source_artifact(build.artifact)))
    }
}
