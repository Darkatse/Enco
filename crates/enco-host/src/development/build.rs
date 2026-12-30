//! Building one plugin source into a component.
//!
//! For the same source and SDK, an earlier build is reused while its component is still stored, and
//! only rustdoc may run, when the source has no navigation manual yet. A fresh build runs under the
//! SDK's toolchain and fails when that toolchain cannot build, on any clippy warning, or on a
//! component that does not load with an empty configuration.
//!
//! Either way, the source must hold still while the build reads it: a change to any file other than
//! `Cargo.lock` and the README's generated section fails the build, so the component and the
//! navigation manual are recorded for the source they came from.
use super::{
    CommonError, Development, EntryError, EntryProblem, HostFault, ToolchainProblem,
    cache::Build,
    error::{entry, io},
    navigation, process, readme,
    tree::FileTree,
};
use crate::{environment::ChildEnvironment, limits::BUILD_DIAGNOSTICS};
use enco_core::{ContentHash, IntentPath, PluginName, PluginSettings, Utc};
use enco_kernel::{ArtifactSource, LoadError, Store, StoreError};
use serde::Serialize;
use serde_json::Value;
use std::path::{Path, PathBuf};
use tokio::process::Command;
use tokio_util::sync::CancellationToken;

/// The target every plugin component is compiled for.
pub(crate) const TARGET: &str = "wasm32-wasip2";

/// Cargo's build directory for home plugins, in the home's data directory; build logs live under it
/// and go when it is cleaned.
const TARGET_DIR: &str = "target";

/// What happened to one plugin source during an apply.
#[derive(Serialize)]
pub struct BuildResult {
    /// Plugin whose source was built or reused.
    pub name: PluginName,
    /// Whether a stored build of the same source and SDK was used, so Cargo did not run.
    pub reused: bool,
    /// Whether the component differs from the registered one, or none is registered; only then is
    /// the new code registered.
    pub code_changed: bool,
    /// At most `BUILD_DIAGNOSTICS` distinct compiler messages, errors first; empty when the build
    /// was reused.
    pub diagnostics: Vec<String>,
    /// Path to Cargo's complete output, retained until the build directory is cleaned; absent on reuse.
    pub log: Option<PathBuf>,
}

/// Why one plugin's source did not build.
#[derive(Debug)]
pub enum BuildFailure {
    /// An entry of the plugin's directory cannot be used as it is, such as its README.
    Unusable(EntryError),
    /// A Cargo command failed.
    Cargo {
        /// The command: `clippy`, `build` or `doc`.
        stage: &'static str,
        /// Diagnostic excerpts, or the error output when Cargo reported none.
        diagnostics: Vec<String>,
        /// Where Cargo's complete output is stored.
        log: PathBuf,
    },
    /// Cargo succeeded but produced no Wasm component for the plugin; the path is the stored log.
    NoArtifact(PathBuf),
    /// The component does not load with an empty configuration, which every plugin must accept.
    EmptySettings(LoadError),
    /// The component is larger than one piece of registered content may be.
    TooLarge {
        /// The component's size in bytes.
        bytes: usize,
    },
    /// Files in the source directory changed while the build was reading them.
    SourceChanged,
    /// The pinned Rust toolchain cannot build plugins in the environment the build gets.
    ///
    /// This is checked before Cargo runs. What that environment leads to is registered under
    /// `[env]`; installing a toolchain downloads it, so the owner does that.
    Toolchain {
        /// The toolchain the SDK pins, as rustup names it.
        channel: String,
        /// What is missing or wrong.
        problem: ToolchainProblem,
    },
}

/// Why a build gave no component: the plugin's own failure, or what ends the whole operation.
#[derive(Debug)]
pub(super) enum BuildError {
    /// The plugin did not build; the others still may.
    Plugin(BuildFailure),
    /// What any operation may meet.
    Common(CommonError),
}

impl From<BuildFailure> for BuildError {
    fn from(failure: BuildFailure) -> Self {
        Self::Plugin(failure)
    }
}

impl From<EntryError> for BuildFailure {
    fn from(error: EntryError) -> Self {
        Self::Unusable(error)
    }
}

impl From<EntryError> for BuildError {
    fn from(error: EntryError) -> Self {
        Self::Plugin(error.into())
    }
}

impl From<CommonError> for BuildError {
    fn from(error: CommonError) -> Self {
        Self::Common(error)
    }
}

impl From<HostFault> for BuildError {
    fn from(error: HostFault) -> Self {
        Self::Common(error.into())
    }
}

impl From<StoreError> for BuildError {
    fn from(error: StoreError) -> Self {
        Self::Common(error.into())
    }
}

/// How the bytes were obtained, before they are compared with registered code.
pub(super) struct Compiled {
    pub reused: bool,
    pub diagnostics: Vec<String>,
    pub log: Option<PathBuf>,
}

pub(super) struct Built {
    pub artifact: ArtifactSource,
    /// Content address of the SDK the bytes were built with.
    pub sdk: ContentHash,
    pub tree: FileTree,
    pub compiled: Compiled,
}

impl Built {
    pub fn result(
        self,
        name: PluginName,
        code_changed: bool,
    ) -> (ArtifactSource, ContentHash, FileTree, BuildResult) {
        (
            self.artifact,
            self.sdk,
            self.tree,
            BuildResult {
                name,
                reused: self.compiled.reused,
                code_changed,
                diagnostics: self.compiled.diagnostics,
                log: self.compiled.log,
            },
        )
    }
}

impl Development {
    pub(super) async fn build(
        &self,
        name: &PluginName,
        source: FileTree,
        cached: Option<Build>,
        registered: Option<ContentHash>,
        environment: &ChildEnvironment,
        cancel: &CancellationToken,
    ) -> Result<Built, BuildError> {
        let directory = IntentPath::Plugin(name.clone()).locate(&self.home);
        let sdk = self.sdk.hash();
        if let Some(build) = cached {
            let retained = self.store.held_artifact(&build.artifact).await?.is_some();
            if Some(build.artifact) == registered || retained {
                // A build stored before manuals existed has none; rustdoc alone adds it.
                if navigation::stored(&self.store, source.hash())
                    .await?
                    .is_none()
                {
                    self.check_toolchain(name, environment, cancel).await?;
                    let manual = self.navigation(name, environment, cancel).await?;
                    self.unchanged(&directory, &source).await?;
                    self.remember_navigation(source.hash(), &manual).await?;
                }
                return Ok(Built {
                    artifact: ArtifactSource::Stored(build.artifact),
                    sdk: build.sdk,
                    tree: source,
                    compiled: Compiled {
                        reused: true,
                        diagnostics: Vec::new(),
                        log: None,
                    },
                });
            }
        }

        let toolchain = self.check_toolchain(name, environment, cancel).await?;
        let (bytes, compiled) = self.compile(name, environment, cancel).await?;
        // The component is registered content, which crosses to other nodes whole.
        if bytes.len() > crate::CONTENT_MAX_BYTES {
            return Err(BuildFailure::TooLarge { bytes: bytes.len() }.into());
        }
        let loaded = self
            .runtime
            .load(&bytes, &PluginSettings::default())
            .await
            .map_err(BuildFailure::EmptySettings)?;
        readme::write(&directory, &loaded).await?;
        let manual = self.navigation(name, environment, cancel).await?;
        let after = self.unchanged(&directory, &source).await?;
        self.store
            .remember_build(Build {
                tree: after.hash(),
                sdk,
                artifact: ContentHash::of(&bytes),
                toolchain,
                created_at: Utc::now(),
            })
            .await?;
        self.remember_navigation(after.hash(), &manual).await?;
        Ok(Built {
            artifact: ArtifactSource::Bytes(bytes),
            sdk,
            tree: after,
            compiled,
        })
    }

    async fn compile(
        &self,
        name: &PluginName,
        environment: &ChildEnvironment,
        cancel: &CancellationToken,
    ) -> Result<(Vec<u8>, Compiled), BuildError> {
        let location = IntentPath::Plugin(name.clone()).locate(&self.home);
        let directory = tokio::fs::canonicalize(&location)
            .await
            .map_err(|error| io(&location, &error))?;
        let mut log = Vec::new();
        let mut messages = Vec::new();
        let mut artifact = None;
        for stage in ["clippy", "build"] {
            let configure = |command: &mut Command| {
                command
                    .current_dir(&directory)
                    .args([
                        stage,
                        "--lib",
                        "--release",
                        "--message-format=json-render-diagnostics",
                        "--target-dir",
                    ])
                    .arg(self.home.data().join(TARGET_DIR));
                if stage == "clippy" {
                    command.args(["--", "-D", "warnings"]);
                }
            };
            let output = process::run(
                "cargo",
                configure,
                environment,
                self.sdk.toolchain(),
                cancel,
            )
            .await?;
            log.extend_from_slice(&output.stdout);
            log.extend_from_slice(&output.stderr);
            parse_messages(
                &output.stdout,
                &directory.join("Cargo.toml"),
                &mut messages,
                &mut artifact,
            );
            if !output.status.success() {
                let failed = self.stage_failed(name, stage, &log, messages, &output.stderr);
                return Err(failed.await.into());
            }
        }
        let log = self.build_log(name, &log).await?;
        let Some(artifact) = artifact else {
            return Err(BuildFailure::NoArtifact(log).into());
        };
        let bytes = tokio::fs::read(&artifact)
            .await
            .map_err(|error| io(&artifact, &error))?;
        Ok((
            bytes,
            Compiled {
                reused: false,
                diagnostics: excerpts(messages),
                log: Some(log),
            },
        ))
    }

    /// Read the plugin directory again after the build ran in it.
    ///
    /// Fails with `SourceChanged` when anything but `Cargo.lock` and the README's generated section
    /// differs from `source`, the directory as the build first read it.
    async fn unchanged(
        &self,
        directory: &Path,
        source: &FileTree,
    ) -> Result<FileTree, BuildFailure> {
        let after = FileTree::read(directory).await?;
        let readme = directory.join(readme::FILE);
        let before_manifest = source.manifest();
        if after
            .manifest()
            .changes(&before_manifest)
            .into_iter()
            .any(|path| path.as_str() != "Cargo.lock" && path.as_str() != readme::FILE)
            || authored_readme(&readme, source)? != authored_readme(&readme, &after)?
        {
            return Err(BuildFailure::SourceChanged);
        }
        Ok(after)
    }

    /// Store a failed Cargo stage's log and describe the failure by its diagnostics, or by Cargo's
    /// error output when it reported none.
    pub(super) async fn stage_failed(
        &self,
        name: &PluginName,
        stage: &'static str,
        log: &[u8],
        messages: Vec<(bool, String)>,
        stderr: &[u8],
    ) -> BuildFailure {
        let log = match self.build_log(name, log).await {
            Ok(path) => path,
            Err(error) => return error.into(),
        };
        let mut diagnostics = excerpts(messages);
        if diagnostics.is_empty() {
            diagnostics.push(String::from_utf8_lossy(stderr).into_owned());
        }
        BuildFailure::Cargo {
            stage,
            diagnostics,
            log,
        }
    }

    async fn build_log(&self, name: &PluginName, bytes: &[u8]) -> Result<PathBuf, EntryError> {
        let directory = self.home.data().join(TARGET_DIR).join("logs");
        tokio::fs::create_dir_all(&directory)
            .await
            .map_err(|error| io(&directory, &error))?;
        let path = directory.join(format!("{name}-{}.log", ulid::Ulid::generate()));
        tokio::fs::write(&path, bytes)
            .await
            .map_err(|error| io(&path, &error))?;
        Ok(path)
    }
}

fn authored_readme(path: &Path, tree: &FileTree) -> Result<String, EntryError> {
    let bytes = tree.files.get(readme::FILE).map_or(&[][..], Vec::as_slice);
    let text = std::str::from_utf8(bytes).map_err(|_| entry(path, EntryProblem::NotText))?;
    readme::authored(path, text)
}

pub(super) fn parse_messages(
    bytes: &[u8],
    manifest: &Path,
    diagnostics: &mut Vec<(bool, String)>,
    artifact: &mut Option<PathBuf>,
) {
    for line in bytes.split(|byte| *byte == b'\n') {
        let Ok(message) = serde_json::from_slice::<Value>(line) else {
            continue;
        };
        match message["reason"].as_str() {
            Some("compiler-message") => {
                let message = &message["message"];
                let level = message["level"].as_str().unwrap_or("diagnostic");
                if !matches!(level, "error" | "warning") {
                    continue;
                }
                let span = message["spans"]
                    .as_array()
                    .and_then(|spans| spans.iter().find(|span| span["is_primary"] == true));
                let location = span.map_or_else(String::new, |span| {
                    format!(
                        "{}:{}:{}: ",
                        span["file_name"].as_str().unwrap_or("source"),
                        span["line_start"],
                        span["column_start"]
                    )
                });
                let code = message
                    .pointer("/code/code")
                    .and_then(Value::as_str)
                    .map_or_else(String::new, |code| format!("[{code}]"));
                diagnostics.push((
                    level == "error",
                    format!(
                        "{location}{level}{code}: {}",
                        message["message"].as_str().unwrap_or("compiler diagnostic")
                    ),
                ));
            }
            Some("compiler-artifact")
                if message["manifest_path"]
                    .as_str()
                    .is_some_and(|path| Path::new(path) == manifest) =>
            {
                if let Some(paths) = message["filenames"].as_array() {
                    *artifact = paths
                        .iter()
                        .filter_map(Value::as_str)
                        .find(|path| path.ends_with(".wasm"))
                        .map(PathBuf::from)
                        .or(artifact.take());
                }
            }
            _ => {}
        }
    }
}

fn excerpts(mut messages: Vec<(bool, String)>) -> Vec<String> {
    messages.sort_by_key(|(error, _)| !error);
    let mut result = Vec::new();
    for (_, message) in messages {
        if !result.contains(&message) {
            result.push(message);
        }
        if result.len() == BUILD_DIAGNOSTICS {
            break;
        }
    }
    result
}
