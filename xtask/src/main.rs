//! The repository's own tasks, run as `cargo xtask`: the gate, the generated documents, the bundled
//! plugins and the build cache.
mod docs;
mod faces;
mod manual;
mod progress;
mod prune;
mod ram_disk;
mod testing;

#[path = "../../plugins/factory.rs"]
mod factory;

use anyhow::{Context, Result, bail};
use cargo_metadata::{DependencyKind, Metadata};
use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
    process::Command,
};

fn workspaces() -> Vec<String> {
    [
        "Cargo.toml",
        "sdk/Cargo.toml",
        "evals/runner/Cargo.toml",
        "plugins/test-fixture/Cargo.toml",
    ]
    .into_iter()
    .map(str::to_owned)
    .chain(factory::PLUGINS.map(|(name, _)| format!("plugins/{name}/Cargo.toml")))
    .collect()
}

fn main() -> Result<()> {
    let invoked = std::env::current_dir()?;
    std::env::set_current_dir(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .context("workspace root")?,
    )?;
    match std::env::args().nth(1).as_deref() {
        Some("boundaries") => boundaries(&metadata()?),
        Some("docs") => {
            let check = std::env::args().any(|a| a == "--check");
            docs::generate(check)?;
            manual::generate(&metadata()?, check)
        }
        Some("build-factory") => build_factory(),
        Some("faces") => {
            let catalog = std::env::args()
                .nth(2)
                .context("usage: cargo xtask faces <sys-face-catalog.json>")?;
            faces::generate(&invoked.join(catalog))
        }
        Some("check") => {
            in_parallel(workspaces(), |manifest| {
                run(
                    "cargo",
                    &["fmt", "--all", "--check", "--manifest-path", &manifest],
                )
            })?;
            let metadata = metadata()?;
            boundaries(&metadata)?;
            lints(&metadata)?;
            file_lengths(&metadata)?;
            docs::generate(true)?;
            build_factory()?;
            testing::run(&metadata)
        }
        Some("prune") => prune::run(&metadata()?, std::env::args().any(|a| a == "--dry-run")),
        _ => bail!(
            "usage: cargo xtask <check|boundaries|docs [--check]|build-factory|prune [--dry-run]|faces <catalog>>"
        ),
    }
}

fn run(program: &str, args: &[&str]) -> Result<()> {
    execute(command(program).args(args))
}

fn execute(command: &mut Command) -> Result<()> {
    let line = command_line(command);
    let status = command
        .status()
        .with_context(|| format!("running {line}"))?;
    if !status.success() {
        bail!("{line} failed ({status})");
    }
    Ok(())
}

fn command_line(command: &Command) -> String {
    std::iter::once(command.get_program())
        .chain(command.get_args())
        .map(OsStr::to_string_lossy)
        .collect::<Vec<_>>()
        .join(" ")
}

/// Compiler commands and tests which invoke Cargo share the gate's offline policy, and an
/// environment without what describes xtask's own package.
///
/// `cargo run` sets those variables for xtask. A build script that watches them, as ring's does,
/// would run again, and everything above it be compiled again, whenever the gate and a Cargo
/// started from a shell take turns.
fn command(program: impl AsRef<OsStr>) -> Command {
    let mut command = Command::new(program);
    command.env("CARGO_NET_OFFLINE", "true");
    for (variable, _) in std::env::vars_os() {
        let name = variable.to_string_lossy();
        if name.starts_with("CARGO_PKG_") || name.starts_with("CARGO_MANIFEST_") {
            command.env_remove(&variable);
        }
    }
    command
}

fn metadata() -> Result<Vec<Metadata>> {
    in_parallel(workspaces(), |manifest| {
        let output = command("cargo")
            .args([
                "metadata",
                "--format-version=1",
                "--no-deps",
                "--manifest-path",
                &manifest,
            ])
            .output()
            .with_context(|| format!("reading metadata for {manifest}"))?;
        if !output.status.success() {
            bail!("{manifest}: {}", String::from_utf8_lossy(&output.stderr));
        }
        serde_json::from_slice(&output.stdout).map_err(Into::into)
    })
}

/// Run `operation` on all `items` at the same time; the results are in the order of the items.
fn in_parallel<I: Send, T: Send>(
    items: impl IntoIterator<Item = I>,
    operation: impl Fn(I) -> Result<T> + Sync,
) -> Result<Vec<T>> {
    std::thread::scope(|scope| {
        let operation = &operation;
        let threads: Vec<_> = items
            .into_iter()
            .map(|item| scope.spawn(move || operation(item)))
            .collect();
        threads
            .into_iter()
            .map(|thread| {
                thread
                    .join()
                    .map_err(|_| anyhow::anyhow!("a parallel step panicked"))?
            })
            .collect()
    })
}

/// Everything `enco-space` may build on. A dependency joins the list once it is examined for
/// what the crate promises: the same result from the same arguments in every process.
const SPACE_DEPENDENCIES: [&str; 3] = ["enco-core", "serde", "thiserror"];

fn boundaries(workspace_metadata: &[Metadata]) -> Result<()> {
    let metadata = &workspace_metadata[0];
    for package in &metadata.packages {
        // Allowed workspace dependencies, and whether the crate is an application boundary,
        // the only place `anyhow` may appear; library crates define errors with thiserror.
        let (allowed, application): (&[&str], bool) = match package.name.as_str() {
            "enco-core" | "enco-manual" => (&[], false),
            "xtask" => (&["enco-manual"], true),
            "enco-space" | "enco-kernel" => (&["enco-core"], false),
            "enco-host" => (
                &["enco-core", "enco-space", "enco-kernel", "enco-manual"],
                false,
            ),
            "enco-wasm" => (&["enco-core", "enco-kernel"], false),
            // Not `enco-kernel`: the link's input is its keys, the member records and the Space
            // version, never a node's configuration.
            "enco-link" => (&["enco-core", "enco-space", "enco-host"], false),
            "enco" => (
                &[
                    "enco-core",
                    "enco-space",
                    "enco-kernel",
                    "enco-host",
                    "enco-link",
                    "enco-wasm",
                ],
                true,
            ),
            name => bail!("unassigned workspace member: {name}"),
        };
        for dep in &package.dependencies {
            if metadata.packages.iter().any(|p| p.name == dep.name)
                && !allowed.contains(&dep.name.as_str())
            {
                bail!(
                    "{} depends on {}; allowed workspace dependencies: {allowed:?}",
                    package.name,
                    dep.name
                );
            }
            if dep.name == "anyhow" && dep.kind == DependencyKind::Normal && !application {
                bail!(
                    "{} depends on anyhow; library crates define errors with thiserror",
                    package.name
                );
            }
            // What every node must compute alike takes only dependencies examined for that.
            if package.name == "enco-space"
                && dep.kind == DependencyKind::Normal
                && !SPACE_DEPENDENCIES.contains(&dep.name.as_str())
            {
                bail!(
                    "enco-space depends on {}; allowed dependencies: {SPACE_DEPENDENCIES:?}",
                    dep.name
                );
            }
        }
    }
    for (manifest, workspace) in workspaces().iter().zip(workspace_metadata).skip(1) {
        let boundary = if manifest.starts_with("evals/") {
            "the evaluator uses the CLI only"
        } else {
            "plugins and SDK use WIT only"
        };
        for package in &workspace.packages {
            for dep in &package.dependencies {
                if metadata.packages.iter().any(|p| p.name == dep.name) {
                    bail!(
                        "{} depends on host crate {}; {boundary}",
                        package.name,
                        dep.name
                    );
                }
            }
        }
    }
    Ok(())
}

/// Every independently built plugin carries the same lint policy as the host, except that what is
/// generated from the WIT may use `unsafe` and have items without docs.
fn lints(workspace_metadata: &[Metadata]) -> Result<()> {
    fn manifest(path: &str) -> Result<toml::Table> {
        let text = std::fs::read_to_string(path).with_context(|| format!("reading {path}"))?;
        toml::from_str(&text).with_context(|| format!("parsing {path}"))
    }
    let root = manifest("Cargo.toml")?;
    let expected = root["workspace"]["lints"].clone();
    for (path, metadata) in workspaces().iter().zip(workspace_metadata) {
        let table = manifest(path)?;
        let independent_plugin = path.starts_with("plugins/") || path.starts_with("sdk/");
        let mut wanted = expected.clone();
        if independent_plugin {
            for lint in ["unsafe_code", "missing_docs"] {
                wanted["rust"][lint] = "deny".into();
            }
        }
        let actual = if independent_plugin {
            table.get("lints")
        } else {
            table.get("workspace").and_then(|v| v.get("lints"))
        };
        if actual != Some(&wanted) {
            bail!("{path}: lint table differs from the root policy");
        }
        if !independent_plugin {
            for package in &metadata.packages {
                let member = manifest(package.manifest_path.as_str())?;
                if member
                    .get("lints")
                    .and_then(|v| v.get("workspace"))
                    .and_then(toml::Value::as_bool)
                    != Some(true)
                {
                    bail!("{} must inherit workspace lints", package.name);
                }
            }
        }
    }
    clippy_settings(&workspace_metadata[0])
}

/// Clippy reads only the nearest `clippy.toml`, so a crate that adds settings of its own
/// begins with the workspace's.
fn clippy_settings(host: &Metadata) -> Result<()> {
    let shared = std::fs::read_to_string("clippy.toml").context("reading clippy.toml")?;
    for package in &host.packages {
        let own = package
            .manifest_path
            .parent()
            .context("package directory")?
            .join("clippy.toml");
        match std::fs::read_to_string(&own) {
            Ok(settings) if !settings.starts_with(&shared) => {
                bail!("{own} must begin with the settings of the workspace's clippy.toml");
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error).with_context(|| format!("reading {own}")),
        }
    }
    Ok(())
}

/// A reader, person or agent, takes in a file whole, and a longer one usually answers two
/// questions. Integration tests read as scenarios, and each test file links a binary of its own.
const SOURCE_LINES: usize = 500;
const TEST_LINES: usize = 1200;

fn file_lengths(workspace_metadata: &[Metadata]) -> Result<()> {
    let root = std::env::current_dir()?;
    let mut long = Vec::new();
    for metadata in workspace_metadata {
        for package in &metadata.packages {
            let dir = package
                .manifest_path
                .parent()
                .context("package directory")?
                .as_std_path();
            for path in rust_files(dir)? {
                let limit = if path.strip_prefix(dir)?.starts_with("tests") {
                    TEST_LINES
                } else {
                    SOURCE_LINES
                };
                let lines = std::fs::read_to_string(&path)?.lines().count();
                if lines > limit {
                    let path = path.strip_prefix(&root).unwrap_or(&path).display();
                    long.push(format!("{path}: {lines} lines (limit {limit})"));
                }
            }
        }
    }
    long.sort();
    if !long.is_empty() {
        bail!("split these files by responsibility:\n{}", long.join("\n"));
    }
    Ok(())
}

fn rust_files(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            if path.file_name().is_some_and(|name| name != "target") {
                files.extend(rust_files(&path)?);
            }
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            files.push(path);
        }
    }
    Ok(files)
}

fn build_factory() -> Result<()> {
    std::fs::create_dir_all("target/factory")?;
    for (name, _) in factory::PLUGINS {
        execute(&mut factory_build(name))?;
        let source = format!(
            "target/plugin-build/wasm32-wasip2/release/{}.wasm",
            name.replace('-', "_")
        );
        let destination = format!("target/factory/{name}.wasm");
        let bytes = std::fs::read(&source).with_context(|| format!("reading {source}"))?;
        let unchanged = match std::fs::read(&destination) {
            Ok(previous) => previous == bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
            Err(error) => return Err(error).with_context(|| format!("reading {destination}")),
        };
        // Identical embedded bytes must not force every application test executable to relink.
        if !unchanged {
            std::fs::write(&destination, bytes)
                .with_context(|| format!("writing {destination}"))?;
        }
    }
    Ok(())
}

fn factory_build(name: &str) -> Command {
    let mut command = command("cargo");
    command.args([
        "build",
        "--manifest-path",
        &format!("plugins/{name}/Cargo.toml"),
        "--target",
        "wasm32-wasip2",
        "--release",
        "--target-dir",
        "target/plugin-build",
    ]);
    command
}

fn clippy() -> Result<()> {
    clippy_builds().iter_mut().try_for_each(execute)
}

/// The host workspace, each Wasm workspace in the plugin target directory, then the evaluator.
fn clippy_builds() -> Vec<Command> {
    let lint = |args: &[&str]| {
        let mut command = command("cargo");
        command
            .arg("clippy")
            .args(args)
            .args(["--all-targets", "--", "-D", "warnings"]);
        command
    };
    let mut builds = vec![lint(&["--workspace"])];
    builds.extend(
        workspaces()
            .iter()
            .filter(|path| path.starts_with("sdk/") || path.starts_with("plugins/"))
            .map(|manifest| {
                lint(&[
                    "--manifest-path",
                    manifest,
                    "--target",
                    "wasm32-wasip2",
                    "--target-dir",
                    "target/plugin-build",
                ])
            }),
    );
    builds.push(lint(&["--manifest-path", "evals/runner/Cargo.toml"]));
    builds
}
