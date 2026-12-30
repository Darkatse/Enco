//! The navigation manual of a plugin source.
//!
//! A build renders it with rustdoc while the source is held still, then stores it by that source,
//! so the manual projection reads it from this node's store and never needs the toolchain.
use super::{
    BuildError, Development, HostFault,
    build::{TARGET, parse_messages},
    error::io,
    process,
    tree::FileTree,
};
use crate::{FullNodeStore, environment::ChildEnvironment};
use enco_core::{ContentHash, IntentPath, PluginName};
use enco_kernel::{Store, StoreError};
use serde_json::Value;
use std::{collections::BTreeMap, path::Path};
use tokio::process::Command;
use tokio_util::sync::CancellationToken;

/// Where rustdoc builds, in the home's data directory: apart from Cargo's `target`.
///
/// rustdoc's JSON is unstable, so `RUSTC_BOOTSTRAP` unlocks it on the pinned toolchain; builds with
/// and without that variable would recompile each other's dependencies in a shared directory.
const TARGET_DIR: &str = "target-doc";

impl Development {
    /// Render the navigation manual of the source now in `plugins/<name>`.
    ///
    /// The caller has checked the toolchain, and checks afterwards that the source did not change
    /// while rustdoc read it.
    pub(super) async fn navigation(
        &self,
        name: &PluginName,
        environment: &ChildEnvironment,
        cancel: &CancellationToken,
    ) -> Result<FileTree, BuildError> {
        let location = IntentPath::Plugin(name.clone()).locate(&self.home);
        let directory = tokio::fs::canonicalize(&location)
            .await
            .map_err(|error| io(&location, &error))?;
        let manifest = directory.join("Cargo.toml");
        let target = self.home.data().join(TARGET_DIR);
        let configure = |command: &mut Command| {
            command
                .current_dir(&directory)
                .args([
                    "doc",
                    "--lib",
                    "--no-deps",
                    "--target",
                    TARGET,
                    "--message-format=json-render-diagnostics",
                    "--target-dir",
                ])
                .arg(&target)
                .env("RUSTC_BOOTSTRAP", "1")
                .env("RUSTDOCFLAGS", enco_manual::RUSTDOCFLAGS);
        };
        let output = process::run(
            "cargo",
            configure,
            environment,
            self.sdk.toolchain(),
            cancel,
        )
        .await?;
        let mut messages = Vec::new();
        parse_messages(&output.stdout, &manifest, &mut messages, &mut None);
        if !output.status.success() {
            let log = [output.stdout.as_slice(), &output.stderr].concat();
            let failed = self.stage_failed(name, "doc", &log, messages, &output.stderr);
            return Err(failed.await.into());
        }
        let library = library(&output.stdout, &manifest)
            .ok_or_else(|| HostFault::Other(format!("cargo doc named no library for {name}")))?;
        let json = target
            .join(TARGET)
            .join("doc")
            .join(format!("{}.json", library.replace('-', "_")));
        let bytes = tokio::fs::read(&json)
            .await
            .map_err(|error| io(&json, &error))?;
        let krate = enco_manual::read(&bytes)
            .map_err(|error| HostFault::Other(format!("{}: {error}", json.display())))?;
        let files = enco_manual::navigation(&krate, "");
        let files = files
            .iter()
            .map(|(path, text)| (path.as_str(), text.clone().into_bytes()));
        Ok(FileTree::from_files(files)?)
    }

    /// Store `manual` as the navigation manual of the plugin source at `tree`.
    pub(super) async fn remember_navigation(
        &self,
        tree: ContentHash,
        manual: &FileTree,
    ) -> Result<(), StoreError> {
        let manual = manual.store(self.store.as_ref()).await?;
        self.store.remember_manual(tree, manual).await
    }
}

/// The navigation manual this node built and stored for the plugin source at `tree`, if its local
/// blobs still exist.
///
/// There is none when no build here stored one, or when its blobs were removed; the next build of
/// the source stores it again.
pub(super) async fn stored(
    store: &FullNodeStore,
    tree: ContentHash,
) -> Result<Option<FileTree>, HostFault> {
    let Some(manual) = store.manual(tree).await? else {
        return Ok(None);
    };
    let Some(raw) = store.held_blob(&manual).await? else {
        return Ok(None);
    };
    let mut files = BTreeMap::new();
    let manifest = super::stored::manifest(manual, &raw).map_err(HostFault::Corrupt)?;
    for (path, hash) in manifest.into_files() {
        let Some(bytes) = store.held_blob(&hash).await? else {
            return Ok(None);
        };
        files.insert(path, bytes);
    }
    Ok(Some(FileTree { files }))
}

/// The library that Cargo documented for the plugin manifest.
fn library(stdout: &[u8], manifest: &Path) -> Option<String> {
    stdout
        .split(|byte| *byte == b'\n')
        .filter_map(|line| serde_json::from_slice::<Value>(line).ok())
        .find(|message| {
            message["reason"] == "compiler-artifact"
                && message["manifest_path"]
                    .as_str()
                    .is_some_and(|path| Path::new(path) == manifest)
        })
        .and_then(|message| message.pointer("/target/name")?.as_str().map(str::to_owned))
}
