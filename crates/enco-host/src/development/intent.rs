//! Preparing one registration from the home: what changed in it since the latest registration.
//!
//! It reads `config.toml`, the standing instructions and every plugin directory, and builds the
//! sources that changed only once all of them can be read. The builds get the environment this
//! node's processes get once the registration stands: the `[env]` of the `config.toml` it
//! brings, else the one that runs.
//!
//! Only the registry decides whether to accept what is prepared here.
use super::{
    BuildResult, Development, DevelopmentError, EntryError, EntryProblem, HomeComparison,
    check_cancelled,
    error::{entry, io},
    home::SourceInput,
    read_entry,
    tree::FileTree,
};
use crate::environment::ChildEnvironment;
use enco_core::{
    CodeIntent, ContentHash, InstructionsChanges, IntentPath, PLUGINS_DIRECTORY, PluginName,
};
use enco_kernel::{
    ArtifactSource, Cause, Environment, RegisteredIntent, RegisteredSource, RegistryError,
};
use serde_json::Value;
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

/// Compare parsed intent while retaining the original bytes for history and rewind.
pub(super) struct ConfigurationInput {
    pub bytes: Vec<u8>,
    pub document: Value,
}

/// File intent and the content offered to the registry are one prepared change.
pub(super) enum Change {
    Code {
        artifact: ArtifactSource,
        tree: FileTree,
    },
    Factory,
    Remove,
    Rename(PluginName),
}

/// A plugin directory that differs from what is registered, as it was read.
struct Changed<'a> {
    name: &'a PluginName,
    code: Option<&'a RegisteredSource>,
    input: SourceInput,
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
        let (artifact, tree, result) = built.result(name.clone(), changed);
        if changed {
            self.plugins.insert(name, Change::Code { artifact, tree });
        }
        self.builds.push(result);
    }

    pub fn changed(&self) -> bool {
        self.configuration.is_some() || !self.plugins.is_empty() || !self.instructions.is_empty()
    }
}

impl Development {
    /// Compare against accepted intent once; the registry owns validation and settings changes.
    ///
    /// `running` is the environment that runs on this node, which the builds get unless the
    /// registration brings a `config.toml`.
    pub(super) async fn prepare(
        &self,
        baseline: &RegisteredIntent,
        running: &Arc<Environment>,
        cancel: &CancellationToken,
    ) -> Result<Prepared, DevelopmentError> {
        check_cancelled(cancel)?;
        let directories = self.directories().await?;
        let registered = directory_sources(&baseline.plugins);
        let missing: Vec<_> = registered
            .keys()
            .filter(|name| !directories.contains(*name))
            .cloned()
            .collect();
        let added: Vec<_> = directories
            .iter()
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
        let (mut prepared, changed) = self.read(baseline, &directories).await?;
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
                .is_some_and(|code| code.intent == CodeIntent::Factory);
            if plugin.factory.is_some() && !directories.contains(name) && !follows {
                prepared.plugins.insert(name.clone(), Change::Factory);
            }
        }
        self.build_changed(&mut prepared, changed, running, cancel)
            .await?;
        Ok(prepared)
    }

    /// What the home holds against `baseline`, read before anything is built.
    ///
    /// It gives the changes of `config.toml` and the standing instructions, and each plugin
    /// directory that has to be built. Fails with every entry that cannot be read, so that
    /// nothing is built for a registration that cannot be made.
    async fn read<'a>(
        &self,
        baseline: &'a RegisteredIntent,
        directories: &'a BTreeSet<PluginName>,
    ) -> Result<(Prepared, Vec<Changed<'a>>), DevelopmentError> {
        let mut prepared = Prepared::default();
        let mut errors = Vec::new();
        match self.configuration().await {
            Ok(configuration) => match configuration.comparison(baseline.configuration()) {
                HomeComparison::Changed => prepared.configuration = Some(configuration),
                HomeComparison::TextOnly => prepared.text_only.push(IntentPath::Configuration),
                HomeComparison::Same
                | HomeComparison::Unbuilt
                | HomeComparison::Removed
                | HomeComparison::Absent
                | HomeComparison::Unreadable(_) => {}
            },
            Err(error) => errors.push(error.into()),
        }
        match self.instructions().await.changes(&baseline.instructions) {
            Ok(changes) => prepared.instructions = changes,
            Err(unreadable) => errors.extend(unreadable.into_iter().map(Into::into)),
        }
        let mut changed = Vec::new();
        for name in directories {
            let code = baseline
                .plugins
                .get(name)
                .and_then(|plugin| plugin.code.as_ref());
            match self.source_input(name, code).await {
                Ok(input)
                    if matches!(input.comparison, HomeComparison::Same) && !input.earlier_sdk => {}
                Ok(input) => changed.push(Changed { name, code, input }),
                Err(error) => errors.push(error),
            }
        }
        if errors.is_empty() {
            Ok((prepared, changed))
        } else {
            Err(DevelopmentError::Preparation(errors))
        }
    }

    /// Build each changed source into `prepared`, in the environment `build_environment` gives.
    ///
    /// Fails with every source that did not build.
    async fn build_changed(
        &self,
        prepared: &mut Prepared,
        changed: Vec<Changed<'_>>,
        running: &Arc<Environment>,
        cancel: &CancellationToken,
    ) -> Result<(), DevelopmentError> {
        if changed.is_empty() {
            return Ok(());
        }
        let environment = self.build_environment(prepared.configuration.as_ref(), running)?;
        let mut failures = Vec::new();
        for Changed { name, code, input } in changed {
            check_cancelled(cancel)?;
            let registered = code.and_then(|code| code.artifact);
            let built = self
                .build(
                    name,
                    input.tree,
                    input.cached,
                    registered,
                    &environment,
                    cancel,
                )
                .await;
            match built {
                Ok(built) => prepared.source(name.clone(), built, code),
                Err(DevelopmentError::Cancelled) => return Err(DevelopmentError::Cancelled),
                Err(error) => failures.push(error),
            }
        }
        if failures.is_empty() {
            Ok(())
        } else {
            Err(DevelopmentError::Preparation(failures))
        }
    }

    /// The environment the builds of one registration get: the one this node's processes get
    /// once it stands, with the secrets open now.
    ///
    /// That is the `[env]` of the `config.toml` the registration brings, else the one that
    /// runs. An `[env]` that cannot be registered rejects the registration here as the registry
    /// would, since nothing builds without it.
    fn build_environment(
        &self,
        brought: Option<&ConfigurationInput>,
        running: &Arc<Environment>,
    ) -> Result<ChildEnvironment, RegistryError> {
        let environment = match brought {
            Some(configuration) => Arc::new(
                Environment::from_document(&configuration.document)
                    .map_err(|error| RegistryError::Rejected(vec![Cause::Table(error)]))?,
            ),
            None => running.clone(),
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
        let text = std::str::from_utf8(&bytes).map_err(|_| entry(&path, EntryProblem::NotText))?;
        let document: toml::Value = toml::from_str(text).map_err(|error: toml::de::Error| {
            entry(&path, EntryProblem::Toml(error.to_string()))
        })?;
        let document = serde_json::to_value(document)
            .map_err(|error| entry(&path, EntryProblem::Toml(error.to_string())))?;
        Ok(ConfigurationInput { bytes, document })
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
