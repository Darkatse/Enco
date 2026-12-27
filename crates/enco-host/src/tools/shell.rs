//! The shell tool: running a command in the working directory with a time limit and bounded output.
use super::{LocalPaths, failure::*};
use crate::{environment::ChildEnvironment, limits::*};
use async_trait::async_trait;
use enco_core::*;
use enco_kernel::{CallContext, Secrets, Tool};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::{process::Stdio, sync::Arc, time::Duration};
use tokio::{io::AsyncReadExt, process::Child};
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
                     Cancellation stops the shell; detached descendants are not managed. After shell \
                     exit, output is collected for up to {} ms. Redirect background output to a file: \
                     cmd > out.log 2>&1 &. The command gets ENCO_HOME, which is the \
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
        // The variables are those the Round pinned; a secret's value is the one open now.
        let environment = ChildEnvironment::new(
            self.paths.home.clone(),
            ctx.environment,
            self.secrets.current(),
        );
        // By its path, so that a registered `PATH` without it leaves the shell to repair with.
        let child = environment
            .command("/bin/sh")
            .args(["-c", &arguments.command])
            .current_dir(&cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| failure(code::TOOL_FAILED, format!("{}: {e}", cwd.display())))?;
        collect_output(child, &environment, arguments.timeout_ms, &ctx.cancel).await
    }
}

async fn collect_output(
    mut child: Child,
    environment: &ChildEnvironment,
    timeout_ms: u64,
    cancel: &CancellationToken,
) -> Result<Outcome, Failure> {
    let Some(mut stdout) = child.stdout.take() else {
        return Err(failure(code::TOOL_FAILED, "shell stdout was not piped"));
    };
    let Some(mut stderr) = child.stderr.take() else {
        return Err(failure(code::TOOL_FAILED, "shell stderr was not piped"));
    };
    let mut captured_stdout = CapturedOutput::new(environment);
    let mut captured_stderr = CapturedOutput::new(environment);
    let (mut stdout_open, mut stderr_open) = (true, true);
    let (mut stdout_buffer, mut stderr_buffer) = ([0; 8192], [0; 8192]);
    let deadline = tokio::time::sleep(Duration::from_millis(timeout_ms));
    let exit_grace = tokio::time::sleep(SHELL_EXIT_GRACE);
    tokio::pin!(deadline, exit_grace);
    let mut status: Option<std::process::ExitStatus> = None;
    // Descendants can inherit the pipes. Once the shell exits, bound the remaining drain.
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
            return Ok(Outcome::Ok {
                value,
                images: vec![],
                outgoing: None,
            });
        }
        tokio::select! {
            biased;
            _ = cancel.cancelled() => break failure(
                code::CANCELLED,
                "command was cancelled and killed; it may have partially run",
            ),
            _ = &mut deadline => break failure(
                code::TIMEOUT,
                format!("command timed out after {timeout_ms} ms and was killed; it may have partially run"),
            ),
            result = child.wait(), if status.is_none() => match result {
                Ok(exit) => {
                    status = Some(exit);
                    exit_grace.as_mut().reset(tokio::time::Instant::now() + SHELL_EXIT_GRACE);
                }
                Err(e) => break failure(code::TOOL_FAILED, e.to_string()),
            },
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
    // P0 owns the shell process, not detached descendants. Close pipes after reaping it.
    if let Err(error) = child.kill().await {
        tracing::debug!(%error, "shell kill raced with exit");
    }
    if let Err(error) = child.wait().await {
        return Ok(Outcome::Unknown {
            failure: failure(code::TOOL_FAILED, format!("cannot reap shell: {error}")),
        });
    }
    Ok(Outcome::Unknown {
        failure: interruption,
    })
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
