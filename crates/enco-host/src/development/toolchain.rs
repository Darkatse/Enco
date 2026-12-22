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
    // No `--` after `exec`: dash takes it for the program to run.
    format!(r#"exec {COMPILER} "$@""#)
}

/// A shell that gets what the build of `plugin` gets: its environment, the pinned toolchain, and
/// the directory its Cargo runs in.
///
/// A relative `RUSTC` names a file from that directory.
struct Probe<'a> {
    plugin: &'a PluginName,
    directory: PathBuf,
    environment: &'a ChildEnvironment,
    toolchain: &'a str,
    cancel: &'a CancellationToken,
}

impl Probe<'_> {
    /// The failure of the build for `problem` with its toolchain.
    fn failed(&self, problem: ToolchainProblem) -> DevelopmentError {
        DevelopmentError::Build {
            name: self.plugin.clone(),
            failure: BuildFailure::Toolchain {
                channel: self.toolchain.to_owned(),
                problem,
            },
        }
    }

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

    /// What the compiler prints for `args`.
    ///
    /// It runs under the pinned toolchain, so it fails when that is not installed, and may for
    /// another reason: the failure is given in its own words.
    async fn rustc(&self, args: &[&str]) -> Result<String, DevelopmentError> {
        let output = self.run(&compiler_script(), args).await?;
        if !output.status.success() {
            let said = String::from_utf8_lossy(&output.stderr);
            let said = match said.trim() {
                "" => output.status.to_string(),
                said => said.to_owned(),
            };
            return Err(self.failed(ToolchainProblem::Fails { said }));
        }
        String::from_utf8(output.stdout).map_err(|error| DevelopmentError::Host(error.to_string()))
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
        let probe = Probe {
            plugin: name,
            directory: IntentPath::Plugin(name.clone()).locate(&self.home),
            environment,
            toolchain: channel,
            cancel,
        };
        if let Some(program) = probe.unresolved().await? {
            return Err(probe.failed(ToolchainProblem::NotFound { program }));
        }
        let version = probe.rustc(&["-vV"]).await?;
        let release = version
            .lines()
            .find_map(|line| line.strip_prefix("release: "))
            .ok_or_else(|| {
                DevelopmentError::Host(format!("rustc -vV names no release: {version}"))
            })?;
        if release != channel {
            return Err(probe.failed(ToolchainProblem::Release {
                found: release.to_owned(),
            }));
        }
        let sysroot = probe.rustc(&["--print", "sysroot"]).await?;
        let target = Path::new(sysroot.trim_end())
            .join("lib/rustlib")
            .join(TARGET);
        match tokio::fs::try_exists(&target).await {
            Ok(true) => Ok(version),
            Ok(false) => Err(probe.failed(ToolchainProblem::Target)),
            Err(error) => Err(DevelopmentError::Host(format!(
                "{}: {error}",
                target.display()
            ))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `/bin/sh` is another shell from one system to the next: bash on macOS, dash on Debian.
    #[tokio::test]
    async fn the_scripts_run_in_whichever_shell_sh_is() {
        let shells = ["/bin/sh", "/bin/dash", "/bin/bash"];
        for shell in shells.into_iter().filter(|shell| Path::new(shell).exists()) {
            let run = async |script: String, compiler: &str| {
                let mut command = Command::new(shell);
                command.args(["-c", &script, "sh", "-vV"]);
                let output = command.env("RUSTC", compiler).output().await.unwrap();
                assert!(output.status.success(), "{shell}: {output:?}");
                String::from_utf8(output.stdout).unwrap()
            };
            assert_eq!(run(compiler_script(), "echo").await, "-vV\n", "{shell}");
            assert_eq!(run(lookup_script(), "echo").await, "", "{shell}");
            assert_eq!(
                run(lookup_script(), "no-such").await,
                "no-such\n",
                "{shell}"
            );
        }
    }
}
