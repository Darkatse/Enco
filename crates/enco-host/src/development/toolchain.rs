//! Checking, before Cargo runs, that the environment a build gets can build with the SDK's
//! toolchain.
//!
//! The check asks inside that environment: a shell there looks up the programs the host starts
//! for the build, and runs the compiler Cargo would run. The host reads no variable of its own to
//! find them.
use super::{
    BuildFailure, Development, DevelopmentError, ToolchainProblem, build::TARGET, process,
};
use crate::environment::ChildEnvironment;
use enco_core::{IntentPath, PluginName};
use std::path::{Path, PathBuf};
use tokio::process::Command;
use tokio_util::sync::CancellationToken;

/// The compiler Cargo runs, as a shell word: the one `RUSTC` names, else `rustc`.
const COMPILER: &str = r#""${RUSTC-rustc}""#;

/// A shell script that looks up each program the host starts by name for a build: `cargo`, and
/// the compiler it asks.
///
/// It prints the first name that leads to no program in its environment, on a line, and nothing
/// when each leads to one.
fn lookup_script() -> String {
    format!(
        r#"for program in cargo {COMPILER}; do command -v -- "$program" >/dev/null || {{ printf '%s\n' "$program"; break; }}; done"#
    )
}

/// A shell script that runs the compiler with the script's arguments.
fn compiler_script() -> String {
    format!(r#"exec -- {COMPILER} "$@""#)
}

/// A shell that gets what one build gets: its environment, the pinned toolchain, and the
/// directory its Cargo runs in, from which a relative `RUSTC` names a file.
struct Probe<'a> {
    directory: PathBuf,
    environment: &'a ChildEnvironment,
    toolchain: &'a str,
    cancel: &'a CancellationToken,
}

impl Probe<'_> {
    /// Run `script` with `args` there.
    async fn run(&self, script: &str, args: &[&str]) -> Result<process::Output, DevelopmentError> {
        let configure = |command: &mut Command| {
            command
                .current_dir(&self.directory)
                .args(["-c", script, "sh"])
                .args(args);
        };
        process::run(
            "/bin/sh",
            configure,
            self.environment,
            self.toolchain,
            self.cancel,
        )
        .await
    }

    /// The first name the host starts for the build that leads to no program; none when each
    /// leads to one.
    async fn unresolved(&self) -> Result<Option<String>, DevelopmentError> {
        let output = self.run(&lookup_script(), &[]).await?;
        if !output.status.success() {
            return Err(DevelopmentError::Host(format!(
                "the build's programs could not be looked up: {}",
                String::from_utf8_lossy(&output.stderr)
            )));
        }
        Ok(String::from_utf8_lossy(&output.stdout)
            .strip_suffix('\n')
            .map(str::to_owned))
    }

    /// What the compiler prints for `args`; none when it fails.
    async fn rustc(&self, args: &[&str]) -> Result<Option<String>, DevelopmentError> {
        let output = self.run(&compiler_script(), args).await?;
        if !output.status.success() {
            return Ok(None);
        }
        String::from_utf8(output.stdout)
            .map(Some)
            .map_err(|error| DevelopmentError::Host(error.to_string()))
    }
}

impl Development {
    /// Check that the build of `name` can run: its environment leads to the programs the host
    /// starts, and the SDK's toolchain and the plugin target are installed.
    ///
    /// Returns the `rustc -vV` text the build record keeps.
    pub(super) async fn check_toolchain(
        &self,
        name: &PluginName,
        environment: &ChildEnvironment,
        cancel: &CancellationToken,
    ) -> Result<String, DevelopmentError> {
        let channel = self.sdk.toolchain();
        let failed = |problem| DevelopmentError::Build {
            name: name.clone(),
            failure: BuildFailure::Toolchain {
                channel: channel.to_owned(),
                problem,
            },
        };
        let probe = Probe {
            directory: IntentPath::Plugin(name.clone()).locate(&self.home),
            environment,
            toolchain: channel,
            cancel,
        };
        if let Some(program) = probe.unresolved().await? {
            return Err(failed(ToolchainProblem::NotFound { program }));
        }
        // The compiler runs under the pinned toolchain, so it fails when that is not installed.
        let version = probe
            .rustc(&["-vV"])
            .await?
            .ok_or_else(|| failed(ToolchainProblem::Missing))?;
        let release = version
            .lines()
            .find_map(|line| line.strip_prefix("release: "))
            .ok_or_else(|| {
                DevelopmentError::Host(format!("rustc -vV names no release: {version}"))
            })?;
        if release != channel {
            return Err(failed(ToolchainProblem::Release {
                found: release.to_owned(),
            }));
        }
        let sysroot = probe
            .rustc(&["--print", "sysroot"])
            .await?
            .ok_or_else(|| failed(ToolchainProblem::Missing))?;
        let target = Path::new(sysroot.trim_end())
            .join("lib/rustlib")
            .join(TARGET);
        match tokio::fs::try_exists(&target).await {
            Ok(true) => Ok(version),
            Ok(false) => Err(failed(ToolchainProblem::Target)),
            Err(error) => Err(DevelopmentError::Host(format!(
                "{}: {error}",
                target.display()
            ))),
        }
    }
}
