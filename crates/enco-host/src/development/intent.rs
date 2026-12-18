//! Preparing the Space's registration from the units an apply read: what changed in them since
//! the latest registration.
//!
//! The units are compared first, and the sources that changed are built afterwards. The builds
//! get the environment this node's processes get once the registration stands: the `[env]` of
//! the `config.toml` it brings with the node's own laid over it, else the one in effect.
//!
//! Only the registry decides whether to accept what is prepared here.
use super::{
    BuildResult, Development, DevelopmentError, EntryError, EntryProblem, HomeComparison,
    cache::Build,
    check_cancelled,
    error::{entry, io},
    home::SpaceUnits,
    instructions, read_entry,
    tree::FileTree,
};
use crate::environment::ChildEnvironment;
use enco_core::{
    ContentHash, InstructionsChanges, IntentPath, PLUGINS_DIRECTORY, PluginName, Scope,
};
use enco_kernel::{
    ArtifactSource, Cause, Environment, NodeSettings, RegisteredIntent, RegisteredSource,
    RegistryError,
};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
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

/// Compare parsed intent while retaining the original bytes for history and rewind.
pub(super) struct ConfigurationInput {
    pub bytes: Vec<u8>,
    pub document: Value,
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

/// Where the builds of one registration read their variables from, on this node.
pub(super) struct NodeEnvironment {
    /// The variables in effect on the node now.
    pub in_effect: Arc<Environment>,
    /// The settings of the node's own configuration, whose variables are laid over those of a
    /// `config.toml` the registration brings.
    pub node: NodeSettings,
}

impl NodeEnvironment {
    /// What `view` holds: the variables in effect, and the node's own settings.
    pub fn of(view: &enco_kernel::View) -> Self {
        Self {
            in_effect: view.environment.clone(),
            node: view.node.settings.clone(),
        }
    }
}

/// What the home holds of the Space's intent beyond what is registered, compared and not yet
/// built.
pub(super) struct Unbuilt {
    /// The changes that need no build.
    prepared: Prepared,
    /// The plugin directories to build.
    sources: Vec<ChangedSource>,
}

/// A plugin directory whose files differ from the registered source, or whose registered code
/// was built with another SDK than this host's.
struct ChangedSource {
    name: PluginName,
    /// The code registered under the name, when there is one.
    code: Option<RegisteredSource>,
    tree: FileTree,
    /// The retained build of these files with this host's SDK, when there is one.
    cached: Option<Build>,
}

impl Prepared {
    fn source(
        &mut self,
        name: PluginName,
        built: super::build::Built,
        code: Option<&RegisteredSource>,
    ) {
        let changed = code.is_none_or(|code| !code.matches_source_artifact(built.artifact.hash()));
        let comparison = HomeComparison::between(
            Some(built.tree.hash()),
            code.and_then(RegisteredSource::source),
            Some(!changed),
        );
        if comparison == HomeComparison::TextOnly {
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
}

impl Development {
    /// What registering `units` changes in the Space's intent beyond `baseline`, with the
    /// sources that have to be built first.
    ///
    /// Nothing is built here. The registry owns validation and settings changes.
    pub(super) async fn space_changes(
        &self,
        units: SpaceUnits,
        baseline: &RegisteredIntent,
        cancel: &CancellationToken,
    ) -> Result<Unbuilt, DevelopmentError> {
        check_cancelled(cancel)?;
        let registered = directory_sources(&baseline.plugins);
        let missing: Vec<_> = registered
            .keys()
            .filter(|name| !units.plugins.contains_key(*name))
            .cloned()
            .collect();
        let added: Vec<_> = units
            .plugins
            .keys()
            .filter(|name| !registered.contains_key(*name))
            .cloned()
            .collect();
        if !missing.is_empty() && !added.is_empty() {
            return Err(DevelopmentError::AmbiguousRename {
                missing,
                added,
                latest: baseline.accepted()?.id,
            });
        }
        self.sdk.write(&self.home).await?;
        let mut prepared = Prepared {
            instructions: instructions::changes(&units.instructions, &baseline.instructions),
            ..Prepared::default()
        };
        match units
            .configuration
            .comparison(baseline.configuration().map(super::home::registered))
        {
            HomeComparison::Changed => prepared.configuration = Some(units.configuration),
            HomeComparison::TextOnly => prepared.text_only.push(IntentPath::Configuration),
            HomeComparison::Same
            | HomeComparison::Unbuilt
            | HomeComparison::Removed
            | HomeComparison::Absent
            | HomeComparison::Unreadable(_) => {}
        }
        for name in missing.iter().filter(|name| {
            baseline
                .plugins
                .get(*name)
                .is_none_or(|plugin| plugin.factory.is_none())
        }) {
            prepared.plugins.insert(name.clone(), Change::Remove);
        }
        // A name this host reserves follows it unless a directory takes it over.
        for (name, plugin) in &baseline.plugins {
            let follows = plugin
                .code
                .as_ref()
                .is_some_and(|code| matches!(code, RegisteredSource::Factory { .. }));
            if plugin.factory.is_some() && !units.plugins.contains_key(name) && !follows {
                prepared.plugins.insert(name.clone(), Change::Factory);
            }
        }
        let mut sources = Vec::new();
        for (name, tree) in units.plugins {
            let code = baseline
                .plugins
                .get(&name)
                .and_then(|plugin| plugin.code.as_ref());
            let standing = self.source_standing(&tree, code).await?;
            if standing.comparison != HomeComparison::Same || standing.another_sdk {
                sources.push(ChangedSource {
                    name,
                    code: code.cloned(),
                    tree,
                    cached: standing.cached,
                });
            }
        }
        Ok(Unbuilt { prepared, sources })
    }

    /// Build each source of `unbuilt`, in the environment `build_environment` gives, and give
    /// the complete change.
    ///
    /// `environment` is what the builds read their variables from. Fails with every source
    /// that did not build.
    pub(super) async fn build_changed(
        &self,
        unbuilt: Unbuilt,
        environment: &NodeEnvironment,
        cancel: &CancellationToken,
    ) -> Result<Prepared, DevelopmentError> {
        let Unbuilt {
            mut prepared,
            sources,
        } = unbuilt;
        if sources.is_empty() {
            return Ok(prepared);
        }
        let environment = self.build_environment(prepared.configuration.as_ref(), environment)?;
        let mut failures = Vec::new();
        for source in sources {
            check_cancelled(cancel)?;
            let ChangedSource {
                name,
                code,
                tree,
                cached,
            } = source;
            let registered = code.as_ref().and_then(RegisteredSource::artifact);
            let built = self
                .build(&name, tree, cached, registered, &environment, cancel)
                .await;
            match built {
                Ok(built) => prepared.source(name, built, code.as_ref()),
                Err(DevelopmentError::Cancelled) => return Err(DevelopmentError::Cancelled),
                Err(error) => failures.push(error),
            }
        }
        if failures.is_empty() {
            Ok(prepared)
        } else {
            Err(DevelopmentError::Preparation(failures))
        }
    }

    /// The environment the builds of one registration get: the one this node's processes get
    /// once it stands, with the secrets open now.
    ///
    /// That is the `[env]` of the `config.toml` the registration brings, with the node's own
    /// laid over it; else the one in effect. An `[env]` that cannot be registered rejects the
    /// registration here as the registry would, since nothing builds without it.
    fn build_environment(
        &self,
        brought: Option<&ConfigurationInput>,
        environment: &NodeEnvironment,
    ) -> Result<ChildEnvironment, RegistryError> {
        let environment = match brought {
            Some(configuration) => {
                let shared = Environment::from_document(&configuration.document, Scope::Space)
                    .map_err(|error| RegistryError::Rejected(vec![Cause::Table(error)]))?;
                Arc::new(environment.node.environment(&shared))
            }
            None => environment.in_effect.clone(),
        };
        Ok(ChildEnvironment::new(environment, self.secrets.current()))
    }

    /// Every directory under `plugins`; each must carry a plugin name.
    pub(super) async fn directories(&self) -> Result<BTreeSet<PluginName>, EntryError> {
        let path = self.home.join(PLUGINS_DIRECTORY);
        let Some(mut entries) = read_entry(&path, tokio::fs::read_dir).await? else {
            return Ok(BTreeSet::new());
        };
        let mut names = BTreeSet::new();
        while let Some(item) = entries
            .next_entry()
            .await
            .map_err(|error| io(&path, &error))?
        {
            let location = item.path();
            let kind = item
                .file_type()
                .await
                .map_err(|error| io(&location, &error))?;
            if !kind.is_dir() && !kind.is_symlink() {
                continue;
            }
            let name = item
                .file_name()
                .into_string()
                .map_err(|_| entry(&location, EntryProblem::NotUtf8))?;
            names.insert(
                name.parse()
                    .map_err(|_| entry(&location, EntryProblem::NotPluginName))?,
            );
        }
        Ok(names)
    }

    pub(super) async fn configuration(&self) -> Result<ConfigurationInput, EntryError> {
        let path = IntentPath::Configuration.locate(&self.home);
        let bytes = tokio::fs::read(&path)
            .await
            .map_err(|error| io(&path, &error))?;
        // The original is registered content, which crosses to other nodes whole.
        if bytes.len() > crate::CONTENT_MAX_BYTES {
            let bytes = bytes.len();
            return Err(entry(&path, EntryProblem::TooLarge { bytes }));
        }
        ConfigurationInput::parse(&path, bytes)
    }
}

impl ConfigurationInput {
    /// The configuration the file at `path` holds as `bytes`, when they are a TOML document.
    pub(super) fn parse(path: &Path, bytes: Vec<u8>) -> Result<Self, EntryError> {
        let text = std::str::from_utf8(&bytes).map_err(|_| entry(path, EntryProblem::NotText))?;
        let document: toml::Value = toml::from_str(text)
            .map_err(|error: toml::de::Error| entry(path, EntryProblem::Toml(error.to_string())))?;
        let document = serde_json::to_value(document)
            .map_err(|error| entry(path, EntryProblem::Toml(error.to_string())))?;
        Ok(Self { bytes, document })
    }
}

pub(super) fn directory_sources(
    plugins: &BTreeMap<PluginName, enco_kernel::RegisteredPlugin>,
) -> BTreeMap<PluginName, ContentHash> {
    plugins
        .iter()
        .filter_map(|(name, plugin)| plugin.source().map(|source| (name.clone(), source)))
        .collect()
}
