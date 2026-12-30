use crate::ram_disk::RamDisk;
use anyhow::{Context, Result, bail};
use cargo_metadata::{Message, Metadata};
use std::{
    io::{Read, Write},
    process::{Command, ExitStatus},
    sync::Mutex,
};

/// A test executable, by its package and target, with the command that runs it.
type Harness = (String, Command);
/// How a harness ended, and all it wrote.
type TestOutput = (String, std::io::Result<(ExitStatus, Vec<u8>)>);

pub fn run(metadata: &[Metadata]) -> Result<()> {
    let ram_disk = RamDisk::mount()?;
    let (outputs, checks) = std::thread::scope(|scope| -> Result<_> {
        // The manual is built in a target directory of its own, so it waits for no other build.
        let manual = scope.spawn(|| super::manual::generate(metadata, true));
        let harnesses = build_harnesses(metadata, ram_disk.as_ref())?;
        // Clippy and doctests do not republish host executables, so they can run alongside tests.
        let lints = scope.spawn(|| {
            super::clippy()?;
            doctests(doc_tests(metadata))
        });
        let outputs = run_harnesses(harnesses)?;
        Ok((outputs, [lints.join(), manual.join()]))
    })?;
    let mut failed = Vec::new();
    for (name, output) in outputs {
        let (status, output) = output.with_context(|| format!("running {name}"))?;
        writeln!(std::io::stdout(), "\nTesting {name}")?;
        std::io::stdout().write_all(&output)?;
        if !status.success() {
            failed.push(name);
        }
    }
    for check in checks {
        check.map_err(|_| anyhow::anyhow!("a check alongside the tests panicked"))??;
    }
    if !failed.is_empty() {
        bail!("{} failed", failed.join(", "));
    }
    Ok(())
}

/// Build the harnesses of every workspace; they come in the order they are to start in.
fn build_harnesses(metadata: &[Metadata], ram_disk: Option<&RamDisk>) -> Result<Vec<Harness>> {
    let enco = metadata[0].target_directory.join("debug/enco");
    let threads = std::env::var("RUST_TEST_THREADS");
    // With more threads, tests that build plugins miss their deadlines.
    let threads = threads.as_deref().unwrap_or("5");
    let workspaces = super::workspaces();
    // Cargo has workspaces that share a target directory take turns.
    let built = super::in_parallel(workspaces.iter().zip(metadata), |(manifest, workspace)| {
        let mut harnesses = build(manifest, workspace)?;
        for (_, command) in &mut harnesses {
            command.env("ENCO_BIN", &enco);
            command.env("RUST_TEST_THREADS", threads);
            // The evaluator's tests keep to the drive, where copying `enco` for every trial is free.
            if ram_disk.is_some() && manifest == "Cargo.toml" {
                command.env("TMPDIR", RamDisk::PATH);
            }
        }
        Ok(harnesses)
    })?;
    // Each test build writes `enco` anew, and macOS spends about two seconds on the first run
    // of a new executable; paying it here keeps it out of every test's deadline.
    super::run(enco.as_str(), &["--version"])?;
    // The host's start last: the evaluator has a test that waits out a timeout, and it should not
    // wait for theirs as well.
    Ok(built.into_iter().rev().flatten().collect())
}

fn doctests(commands: Vec<Command>) -> Result<()> {
    let mut failed = false;
    for command in commands {
        let (status, output) = interleaved(command)?;
        std::io::stdout().write_all(&output)?;
        failed |= !status.success();
    }
    if failed {
        bail!("documentation tests failed");
    }
    Ok(())
}

fn cargo(manifest: &str) -> Command {
    let mut command = super::command("cargo");
    command.args(["test", "--workspace", "--manifest-path", manifest]);
    if manifest.starts_with("sdk/") || manifest.starts_with("plugins/") {
        command.args(["--target-dir", "target/plugin-build"]);
    }
    command
}

/// Every workspace's test harnesses built without running them, then its documentation tests,
/// which Cargo cannot build without running.
pub fn builds(metadata: &[Metadata]) -> Vec<Command> {
    let mut builds: Vec<Command> = super::workspaces()
        .iter()
        .map(|manifest| no_run(manifest))
        .collect();
    builds.extend(doc_tests(metadata));
    builds
}

fn doc_tests(metadata: &[Metadata]) -> Vec<Command> {
    super::workspaces()
        .iter()
        .zip(metadata)
        .filter(|(_, workspace)| {
            workspace
                .packages
                .iter()
                .flat_map(|p| &p.targets)
                .any(|t| t.doctest)
        })
        .map(|(manifest, _)| {
            let mut command = cargo(manifest);
            command.arg("--doc");
            command
        })
        .collect()
}

fn no_run(manifest: &str) -> Command {
    let mut command = cargo(manifest);
    command.arg("--no-run");
    command
}

/// Cargo selects the harnesses; finish building host binaries before any test starts.
fn build(manifest: &str, metadata: &Metadata) -> Result<Vec<Harness>> {
    let output = no_run(manifest)
        .arg("--message-format=json")
        .output()
        .with_context(|| format!("building tests for {manifest}"))?;
    std::io::stderr().write_all(&output.stderr)?;
    let mut commands = Vec::new();
    for message in Message::parse_stream(output.stdout.as_slice()) {
        match message? {
            Message::CompilerMessage(message) => {
                if let Some(rendered) = message.message.rendered {
                    std::io::stderr().write_all(rendered.as_bytes())?;
                }
            }
            Message::CompilerArtifact(artifact) if artifact.profile.test => {
                let Some(executable) = artifact.executable else {
                    continue;
                };
                let package = metadata
                    .packages
                    .iter()
                    .find(|p| p.id == artifact.package_id)
                    .context("test package in Cargo metadata")?;
                let directory = artifact
                    .manifest_path
                    .parent()
                    .context("test package directory")?;
                let mut command = super::command(&executable);
                command
                    .current_dir(directory)
                    .env("CARGO_MANIFEST_DIR", directory)
                    .env("CARGO_MANIFEST_PATH", &artifact.manifest_path);
                let variable = if cfg!(target_os = "macos") {
                    "DYLD_FALLBACK_LIBRARY_PATH"
                } else {
                    "LD_LIBRARY_PATH"
                };
                let mut paths = vec![
                    executable
                        .parent()
                        .context("test executable directory")?
                        .as_std_path()
                        .to_owned(),
                ];
                if let Some(existing) = std::env::var_os(variable) {
                    paths.extend(std::env::split_paths(&existing));
                }
                command.env(variable, std::env::join_paths(paths)?);
                commands.push((
                    format!("{} / {}", package.name, artifact.target.name),
                    command,
                ));
            }
            _ => {}
        }
    }
    if !output.status.success() {
        bail!("building tests for {manifest} failed ({})", output.status);
    }
    commands.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(commands)
}

/// Run `harnesses`, a few at a time, each to its end. The outputs are in the order of their names.
fn run_harnesses(harnesses: Vec<Harness>) -> Result<Vec<TestOutput>> {
    let workers = std::thread::available_parallelism()?
        .get()
        .div_ceil(2)
        .min(5);
    let queue = Mutex::new(harnesses.into_iter());
    let outputs = super::in_parallel(0..workers, |_| {
        let mut outputs = Vec::new();
        loop {
            let next = queue
                .lock()
                .map_err(|_| anyhow::anyhow!("test queue poisoned"))?
                .next();
            let Some((name, command)) = next else {
                return Ok(outputs);
            };
            outputs.push((name, interleaved(command)));
        }
    })?;
    let mut outputs: Vec<_> = outputs.into_iter().flatten().collect();
    outputs.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(outputs)
}

/// One pipe keeps diagnostics next to the test results they describe.
fn interleaved(mut command: Command) -> std::io::Result<(ExitStatus, Vec<u8>)> {
    let (mut reader, writer) = std::io::pipe()?;
    let mut child = command.stdout(writer.try_clone()?).stderr(writer).spawn()?;
    drop(command);
    let mut output = Vec::new();
    reader.read_to_end(&mut output)?;
    Ok((child.wait()?, output))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_failed_test_does_not_drop_queued_tests() {
        let executable = std::env::current_exe().unwrap();
        let commands = (0..12)
            .map(|index| {
                let mut command = std::process::Command::new(&executable);
                command.arg(if index % 2 == 0 {
                    "--list"
                } else {
                    "--invalid-test-option"
                });
                (format!("case-{index:02}"), command)
            })
            .collect();
        let outputs = super::run_harnesses(commands).unwrap();
        assert_eq!(outputs.len(), 12);
        for (index, (_, output)) in outputs.into_iter().enumerate() {
            assert_eq!(output.unwrap().0.success(), index % 2 == 0);
        }
    }
}
