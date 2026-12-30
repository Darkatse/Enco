//! The shell tool: running a command in the working directory with a time limit and bounded output.
use super::{LocalPaths, failure::*};
use crate::{
    environment::ChildEnvironment,
    limits::*,
    process_group::ProcessGroup,
    removal::{self, ProtectedDirectories},
};
use async_trait::async_trait;
use enco_core::*;
use enco_kernel::{CallContext, Secrets, Tool};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::{sync::Arc, time::Duration};
use tokio::{
    io::AsyncReadExt,
    process::{ChildStderr, ChildStdout},
};
use tokio_util::sync::CancellationToken;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ShellArguments {
    /// The command line to run.
    command: String,
    /// The directory to run in: relative to the working directory, absolute, or starting with ~ or $ENCO_HOME; the working directory by default.
    cwd: Option<String>,
    /// How long the command may run, in milliseconds.
    #[serde(default = "default_timeout")]
    #[schemars(range(min = 1, max = SHELL_MAX_TIMEOUT_MS))]
    timeout_ms: u64,
}

fn default_timeout() -> u64 {
    SHELL_DEFAULT_TIMEOUT_MS
}

pub(super) struct Shell {
    paths: LocalPaths,
    secrets: Arc<dyn Secrets>,
    spec: ToolSpec,
}

impl Shell {
    pub(super) fn new(paths: LocalPaths, secrets: Arc<dyn Secrets>) -> Result<Self, SchemaError> {
        Ok(Self {
            paths,
            secrets,
            spec: ToolSpec::of::<ShellArguments>(
                "shell_exec",
                format!(
                    "Execute a command with sh -c. Nonzero exit codes are returned as results. \
                     At its time limit or when cancelled, the command is killed with its whole \
                     process group. To leave something running after the command ends, start it in \
                     the background with its output in a file: cmd > out.log 2>&1 &. In a path a \
                     command removes, write a variable as \"${{DIR:?}}\": the command then stops when \
                     the variable is empty. Output is \
                     collected for up to {} ms after the end. The command gets ENCO_HOME, which is the \
                     Enco home, and the variables registered under [env] in config.toml; where the \
                     output holds a secret's value as one of them gave it, [redacted:<secret>] \
                     replaces it.",
                    SHELL_EXIT_GRACE.as_millis()
                ),
                Effect::SideEffect,
            )?,
        })
    }
}

#[async_trait]
impl Tool for Shell {
    fn code(&self) -> NativeCode {
        super::code()
    }

    fn spec(&self) -> ToolSpec {
        self.spec.clone()
    }

    fn uses_machine(&self) -> bool {
        true
    }

    async fn call(&self, ctx: CallContext, args: Map<String, Value>) -> Outcome {
        match self.execute(ctx, args).await {
            Ok(outcome) => outcome,
            Err(failure) => Outcome::Failed { failure },
        }
    }
}

impl Shell {
    async fn execute(
        &self,
        ctx: CallContext,
        args: Map<String, Value>,
    ) -> Result<Outcome, Failure> {
        let arguments: ShellArguments = parse_arguments(args)?;
        let cwd = match &arguments.cwd {
            None => self.paths.working_dir(&ctx.working_dir).await?.to_owned(),
            Some(cwd) => self.paths.resolve(&ctx.working_dir, cwd).await?,
        };
        self.check_removals(&arguments.command, &ctx.working_dir)
            .await?;
        // The variables are those the Round pinned; a secret's value is the one open now.
        let environment = ChildEnvironment::new(
            self.paths.home.clone(),
            ctx.environment,
            self.secrets.current(),
        );
        // By its path, so that a registered `PATH` without it leaves the shell to repair with.
        let mut command = environment.command("/bin/sh");
        command.args(["-c", &arguments.command]).current_dir(&cwd);
        let started = ProcessGroup::start(command)
            .map_err(|e| failure(code::TOOL_FAILED, format!("{}: {e}", cwd.display())))?;
        Ok(run(started, &environment, arguments.timeout_ms, &ctx.cancel).await)
    }

    /// Refuse `command` when a removal in it leads where it should not.
    async fn check_removals(&self, command: &str, working_dir: &WorkingDir) -> Result<(), Failure> {
        let (command, home) = (command.to_owned(), self.paths.home.clone());
        let working_dir = working_dir.path().to_owned();
        let checked = tokio::task::spawn_blocking(move || {
            let user_home = std::env::home_dir();
            let protected = ProtectedDirectories::new(user_home, &home, &working_dir);
            removal::check(&command, &protected)
        });
        match checked.await {
            Ok(checked) => checked.map_err(|refusal| {
                invalid(format!("nothing in the command was executed: {refusal}"))
            }),
            // A blocking task that started is never cancelled, so it panicked.
            Err(error) => std::panic::resume_unwind(error.into_panic()),
        }
    }
}

/// Let the command that was `started` run to its end, and give what it wrote; at its time limit, or
/// once cancelled, kill it.
async fn run(
    (mut command, mut stdout, mut stderr): (ProcessGroup, ChildStdout, ChildStderr),
    environment: &ChildEnvironment,
    timeout_ms: u64,
    cancel: &CancellationToken,
) -> Outcome {
    let mut captured_stdout = CapturedOutput::new(environment);
    let mut captured_stderr = CapturedOutput::new(environment);
    let (mut stdout_open, mut stderr_open) = (true, true);
    let (mut stdout_buffer, mut stderr_buffer) = ([0; 8192], [0; 8192]);
    let deadline = tokio::time::sleep(Duration::from_millis(timeout_ms));
    let exit_grace = tokio::time::sleep(SHELL_EXIT_GRACE);
    tokio::pin!(deadline, exit_grace);
    let mut status: Option<std::process::ExitStatus> = None;
    // Once the shell has exited the command has ended, and nothing interrupts it any more. What it
    // left in the background may hold the pipes open, so what is still to be read of them is
    // bounded.
    let interruption = loop {
        if let Some(status) = status
            && ((!stdout_open && !stderr_open) || exit_grace.is_elapsed())
        {
            let mut value = json!({
                "exit_code": status.code(),
                "stdout": captured_stdout.text(),
                "stderr": captured_stderr.text(),
            });
            if stdout_open || stderr_open {
                value["note"] = json!(
                    "Shell exited; background processes may still be running. \
                     Redirect their output to a file (cmd > out.log 2>&1 &)."
                );
            }
            return Outcome::Ok {
                value,
                images: vec![],
                outgoing: None,
            };
        }
        tokio::select! {
            biased;
            result = command.ended(), if status.is_none() => match result {
                Ok(exit) => {
                    status = Some(exit);
                    exit_grace.as_mut().reset(tokio::time::Instant::now() + SHELL_EXIT_GRACE);
                }
                Err(e) => break failure(code::TOOL_FAILED, e.to_string()),
            },
            _ = cancel.cancelled(), if status.is_none() => break failure(
                code::CANCELLED,
                "command was cancelled and killed; it may have partially run",
            ),
            _ = &mut deadline, if status.is_none() => break failure(
                code::TIMEOUT,
                format!("command timed out after {timeout_ms} ms and was killed; it may have partially run"),
            ),
            _ = &mut exit_grace, if status.is_some() => {},
            read = stdout.read(&mut stdout_buffer), if stdout_open => match read {
                Ok(0) => stdout_open = false,
                Ok(n) => captured_stdout.push(&stdout_buffer[..n]),
                Err(e) => break failure(code::TOOL_FAILED, e.to_string()),
            },
            read = stderr.read(&mut stderr_buffer), if stderr_open => match read {
                Ok(0) => stderr_open = false,
                Ok(n) => captured_stderr.push(&stderr_buffer[..n]),
                Err(e) => break failure(code::TOOL_FAILED, e.to_string()),
            },
        }
    };
    let failure = match command.kill().await {
        Ok(()) => interruption,
        Err(error) => failure(
            code::TOOL_FAILED,
            format!("the command could not be killed and may still be running: {error}"),
        ),
    };
    Outcome::Unknown { failure }
}

/// One stream of the command's output, kept up to `SHELL_OUTPUT_BYTES` and returned with the
/// secrets the command was given masked.
struct CapturedOutput<'e> {
    environment: &'e ChildEnvironment,
    /// How many of the stream's first bytes are kept: the limit, and as many more as it takes to
    /// recognize a secret the limit cuts.
    kept: usize,
    bytes: Vec<u8>,
    /// Whether the stream went on beyond the bytes kept.
    more: bool,
}

impl<'e> CapturedOutput<'e> {
    fn new(environment: &'e ChildEnvironment) -> Self {
        Self {
            environment,
            kept: SHELL_OUTPUT_BYTES + environment.overlap(),
            bytes: Vec::new(),
            more: false,
        }
    }

    fn push(&mut self, bytes: &[u8]) {
        let remaining = self.kept.saturating_sub(self.bytes.len());
        self.bytes
            .extend_from_slice(&bytes[..bytes.len().min(remaining)]);
        self.more |= bytes.len() > remaining;
    }

    /// The stream's first `SHELL_OUTPUT_BYTES` bytes with the secrets masked, cut to that length
    /// again where masking made them longer.
    fn text(&self) -> String {
        let masked = self.environment.mask_start(&self.bytes, SHELL_OUTPUT_BYTES);
        let shown = &masked[..masked.len().min(SHELL_OUTPUT_BYTES)];
        let mut text = String::from_utf8_lossy(shown).into_owned();
        if self.more || self.bytes.len() > SHELL_OUTPUT_BYTES || shown.len() < masked.len() {
            text.push_str("\n[truncated]");
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A command that ended by itself was not killed: what it came to is its result, though it is
    /// cancelled and out of time before that is read.
    #[tokio::test]
    async fn a_command_that_has_ended_gives_its_result_though_it_is_cancelled_and_out_of_time() {
        let home = Home::new("/home/enco".into()).unwrap();
        let environment = ChildEnvironment::new(home, Arc::default(), Arc::default());
        let mut command = environment.command("/bin/sh");
        command.args(["-c", "echo done; exit 3"]);
        let mut started = ProcessGroup::start(command).unwrap();
        started.0.ended().await.unwrap();
        let cancel = CancellationToken::new();
        cancel.cancel();
        let Outcome::Ok { value, .. } = run(started, &environment, 0, &cancel).await else {
            panic!("the command ended by itself");
        };
        let came_to = json!({ "exit_code": 3, "stdout": "done\n", "stderr": "" });
        assert_eq!(value, came_to);
    }
}
