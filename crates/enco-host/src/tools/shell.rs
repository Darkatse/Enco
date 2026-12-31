//! `shell_exec`, which runs a command in the working directory and waits a while for it to end, and
//! `shell_stop`, which stops one that goes on in the background.
use super::{LocalPaths, failure::*};
use crate::{
    background::{BackgroundCommands, LeftRunning, NotStopped},
    command_process::{CommandProcess, Ended, Progress},
    environment::ChildEnvironment,
    limits::*,
    output::BothEnds,
    removal::{self, ProtectedDirectories, stand_in},
    store::OngoingBackgroundCommand,
};
use async_trait::async_trait;
use enco_core::*;
use enco_kernel::{CallContext, Secrets, Tool};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value};
use std::{io, sync::Arc, time::Duration};
use tokio::time::{Instant, sleep_until};
use tokio_util::sync::CancellationToken;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ExecArguments {
    /// The command line to run.
    command: String,
    /// The directory to run in: relative to the working directory, absolute, or starting with ~ or $ENCO_HOME; the working directory by default.
    cwd: Option<String>,
    /// Set this to true for a server, for anything that takes minutes, or for a loop that waits.
    ///
    /// Enco keeps the command running and tells you when it ends, so you need no &, nohup, setsid or log file. Meanwhile you can do other work or answer the owner.
    #[serde(default)]
    background: bool,
}

pub(super) fn exec_spec() -> Result<ToolSpec, SchemaError> {
    ToolSpec::of::<ExecArguments>(
        "shell_exec",
        format!(
            "Run a command with sh -c. Enco waits up to {} s for it to end. With background \
             set to true, it waits only {} s, long enough to show a command that fails at \
             once.\n\n\
             When the command ends, you get its exit code and its output, standard output and \
             standard error together in the order they were written. Output too long to show \
             whole comes back as its beginning and its end, with the path of a file that holds \
             the full result. Do not pipe it into tail: that hides the exit code and, while the \
             command runs, its progress.\n\n\
             A command still running when the wait is over keeps running in the background. \
             You get its id and the file its output goes to, and Enco sends you a message when \
             it ends, so there is no need to check on it or set a reminder. To stop it, call \
             shell_stop with its id. To wait for something outside Enco, run a loop in the \
             background that ends once it is there, such as until <check>; do sleep 30; done. \
             Every command stops when Enco stops; use the system's service manager for \
             anything that should outlive Enco.\n\n\
             When a command removes a path built from a variable, write the variable as \
             \"${{DIR:?}}\", so the command stops if it is empty. Commands get ENCO_HOME, the \
             Enco home, and the variables set under [env] in config.toml. Where a secret's \
             value from them appears unchanged in the output, it is replaced with \
             [redacted:<secret>].",
            COMMAND_WAIT.as_secs(),
            COMMAND_WAIT_IN_BACKGROUND.as_secs()
        ),
        Effect::SideEffect,
    )
}

pub(super) struct ShellExec {
    paths: LocalPaths,
    secrets: Arc<dyn Secrets>,
    background: Arc<BackgroundCommands>,
    spec: ToolSpec,
}

impl ShellExec {
    pub(super) fn new(
        paths: LocalPaths,
        secrets: Arc<dyn Secrets>,
        background: Arc<BackgroundCommands>,
    ) -> Result<Self, SchemaError> {
        Ok(Self {
            paths,
            secrets,
            background,
            spec: exec_spec()?,
        })
    }
}

#[async_trait]
impl Tool for ShellExec {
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
        let started = match self.start(&ctx, args).await {
            Ok(started) => started,
            Err(failure) => return Outcome::Failed { failure },
        };
        let outcome = self.wait(&ctx, started).await;
        outcome.unwrap_or_else(|error| {
            let what =
                format!("the command could not be followed any further and was killed: {error}");
            killed(code::TOOL_FAILED, &what)
        })
    }
}

/// The command of a call, just started.
struct Started {
    process: CommandProcess,
    /// The whole command line.
    line: String,
    started_at: DateTime<Utc>,
    /// How long to wait for it to end.
    wait: Duration,
}

impl ShellExec {
    /// Start the command that `args` give.
    async fn start(&self, ctx: &CallContext, args: Map<String, Value>) -> Result<Started, Failure> {
        let ExecArguments {
            command,
            cwd,
            background,
        } = parse_arguments(args)?;
        let cwd = match &cwd {
            None => self.paths.working_dir(&ctx.working_dir).await?.to_owned(),
            Some(cwd) => self.paths.resolve(&ctx.working_dir, cwd).await?,
        };
        let protected = ProtectedDirectories {
            user_home: std::env::home_dir(),
            enco_home: self.paths.home.clone(),
            working_dir: ctx.working_dir.path().to_owned(),
        };
        check_removals(&command, protected.clone()).await?;
        // The variables are those the Round pinned; a secret's value is the one open now.
        let environment = ChildEnvironment::new(
            self.paths.home.clone(),
            ctx.environment.clone(),
            self.secrets.current(),
        );
        let mut shell = stand_in::shell_with_it(&environment, &command, &protected)
            .map_err(|error| failure(code::TOOL_FAILED, error.to_string()))?;
        shell.current_dir(&cwd);
        let process = CommandProcess::start(shell, &environment)
            .map_err(|e| failure(code::TOOL_FAILED, format!("{}: {e}", cwd.display())))?;
        Ok(Started {
            process,
            line: command,
            started_at: self.background.now(),
            wait: if background {
                COMMAND_WAIT_IN_BACKGROUND
            } else {
                COMMAND_WAIT
            },
        })
    }

    /// Wait for the command to end, and have it kept running when it takes longer.
    ///
    /// It fails when the command cannot be followed any further, which killed it.
    async fn wait(&self, ctx: &CallContext, started: Started) -> io::Result<Outcome> {
        let Started {
            process,
            line,
            started_at,
            wait,
        } = started;
        match wait_for(process, wait, &ctx.cancel).await? {
            Waited::Ended(ended, written) => Ok(Outcome::ok(ended_text(ended, written))),
            Waited::Cancelled => Ok(killed(code::CANCELLED, "command was cancelled and killed")),
            Waited::StillRunning(process, written) => {
                let left = LeftRunning {
                    session: ctx.session.clone(),
                    call: ctx.call,
                    line,
                    started_at,
                    process,
                    written,
                };
                let (command, output) = self.background.keep_running(left).await?;
                let node = ctx.node.as_ref();
                let text = still_running_text(ctx.call, &command, &output, wait, node);
                Ok(Outcome::Ok {
                    value: text.into(),
                    images: Vec::new(),
                    outgoing: None,
                    background: Some(command),
                })
            }
        }
    }
}

/// The outcome of a call whose command was killed: it may have done something before that.
fn killed(code: &str, what: &str) -> Outcome {
    Outcome::Unknown {
        failure: failure(code, format!("{what}; it may have partially run")),
    }
}

/// Refuse `command` when a removal in it leads where it should not.
async fn check_removals(command: &str, protected: ProtectedDirectories) -> Result<(), Failure> {
    let command = command.to_owned();
    let checked = tokio::task::spawn_blocking(move || removal::check(&command, &protected));
    match checked.await {
        Ok(checked) => checked
            .map_err(|refusal| invalid(format!("nothing in the command was executed: {refusal}"))),
        // A blocking task that started is never cancelled, so it panicked.
        Err(error) => std::panic::resume_unwind(error.into_panic()),
    }
}

/// What came of waiting for a command.
enum Waited {
    /// It ended, having written this.
    Ended(Ended, BothEnds),
    /// The call was cancelled, and the command killed.
    Cancelled,
    /// It has not ended, and has written this so far.
    StillRunning(Box<CommandProcess>, BothEnds),
}

/// Wait for a command to end, for `wait` at most, and until `cancel` is cancelled.
///
/// One that ended by itself counts as ended, though the call was cancelled or out of time before
/// that was seen.
async fn wait_for(
    mut process: CommandProcess,
    wait: Duration,
    cancel: &CancellationToken,
) -> io::Result<Waited> {
    let until = Instant::now() + wait;
    let mut written = BothEnds::new(COMMAND_OUTPUT_KEPT_BYTES);
    // Set once it is seen to have ended by itself. Only what it wrote is still to come then.
    let mut has_ended = false;
    loop {
        tokio::select! {
            biased;
            () = cancel.cancelled(), if !has_ended => {
                if process.kill()? {
                    while let Progress::Wrote(..) = process.next().await? {}
                    return Ok(Waited::Cancelled);
                }
                has_ended = true;
            }
            () = sleep_until(until), if !has_ended => {
                has_ended = process.has_ended()?;
                if !has_ended {
                    return Ok(Waited::StillRunning(Box::new(process), written));
                }
            }
            progress = process.next() => match progress? {
                Progress::Wrote(text) => written.push(&text),
                Progress::Ended(ended) => return Ok(Waited::Ended(ended, written)),
            },
        }
    }
}

/// What the Agent reads of a command that has ended: how, and then all it has `written`.
fn ended_text(ended: Ended, written: BothEnds) -> String {
    let mut text = match ended.exit_code {
        Some(code) => format!("Exit code {code}."),
        None => "The command ended without an exit code: something killed it.".into(),
    };
    if ended.left_writing {
        text.push_str(
            " Something it started is still running, and Enco will not tell you when that ends. \
             To be told, drop the & and set background to true.",
        );
    }
    let written = written.into_text();
    if written.is_empty() {
        text.push_str(" The command wrote nothing.");
    } else {
        text.push_str("\n\n");
        text.push_str(&written);
    }
    text
}

/// What the Agent reads of a command that has not ended after `wait`, with the last part of its
/// `output` so far.
///
/// `node` is the one it runs on, given when the Session is on another.
fn still_running_text(
    call: CallId,
    command: &BackgroundCommand,
    output: &str,
    wait: Duration,
    node: Option<&NodeName>,
) -> String {
    let (on_node, and_node) = match node {
        Some(node) => (format!(" on `{node}`"), format!(" and node `{node}`")),
        None => Default::default(),
    };
    let mut text = format!(
        "Still running after {} s, so it keeps running in the background with the id {call}. \
         Enco sends you a message when it ends; meanwhile, go on with other work or end your \
         turn. To stop it, call shell_stop with this id{and_node}. Its output goes to \
         `{}`{on_node}",
        wait.as_secs(),
        command.output_file
    );
    if output.is_empty() {
        text.push_str("; it has written nothing so far.");
    } else {
        text.push_str("; this is the end of what it has written so far:\n\n");
        text.push_str(output);
    }
    text
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct StopArguments {
    /// The id that shell_exec gave for the command.
    id: CallId,
}

pub(super) fn stop_spec() -> Result<ToolSpec, SchemaError> {
    ToolSpec::of::<StopArguments>(
        "shell_stop",
        "Stop one of your commands in the background, along with every program it started. What it has already done is not undone.",
        Effect::Idempotent,
    )
}

pub(super) struct ShellStop {
    background: Arc<BackgroundCommands>,
    spec: ToolSpec,
}

impl ShellStop {
    pub(super) fn new(background: Arc<BackgroundCommands>) -> Result<Self, SchemaError> {
        Ok(Self {
            background,
            spec: stop_spec()?,
        })
    }
}

#[async_trait]
impl Tool for ShellStop {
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
        let stopped = match parse_arguments(args) {
            Ok(StopArguments { id }) => self.background.stop(ctx.session.id, id).await,
            Err(failure) => return Outcome::Failed { failure },
        };
        match stopped {
            Ok(()) => Outcome::ok("It has stopped. A message follows with the end of its output."),
            Err(NotStopped::NotRunning(running)) => Outcome::Failed {
                failure: invalid(not_running_text(&running, ctx.node.as_ref())),
            },
            Err(error) => Outcome::Failed {
                failure: failure(code::TOOL_FAILED, error.to_string()),
            },
        }
    }
}

/// What the Agent reads when no command of its with the id it gave is running here, but only those in
/// `running`.
///
/// `node` is this node, given when the Session is on another.
fn not_running_text(running: &[OngoingBackgroundCommand], node: Option<&NodeName>) -> String {
    let here = node.map_or_else(|| "here".into(), |node| format!("on `{node}`"));
    let mut text = format!(
        "no command of yours with this id is running {here}; when one ends, a message says so."
    );
    if !running.is_empty() {
        let running = running
            .iter()
            .map(|OngoingBackgroundCommand { call, command, .. }| {
                format!("{call} (`{}`)", command.line)
            });
        let running = running.collect::<Vec<_>>().join(", ");
        text.push_str(&format!(" Still running {here}: {running}."));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A command that ended by itself was not killed, though its call was cancelled and out of time
    /// before that was seen.
    #[tokio::test]
    async fn a_command_that_ended_counts_as_ended_though_its_call_is_cancelled_and_out_of_time() {
        let home = Home::new("/home/enco".into()).unwrap();
        let environment = ChildEnvironment::new(home, Arc::default(), Arc::default());
        let mut command = environment.command("/bin/sh");
        command.args(["-c", "echo done; exit 3"]);
        let mut process = CommandProcess::start(command, &environment).unwrap();
        while !process.has_ended().unwrap() {
            tokio::task::yield_now().await;
        }
        let cancel = CancellationToken::new();
        cancel.cancel();
        let waited = wait_for(process, Duration::ZERO, &cancel).await.unwrap();
        let Waited::Ended(ended, written) = waited else {
            panic!("the command ended by itself");
        };
        assert_eq!(ended.exit_code, Some(3));
        assert_eq!(written.into_text(), "done\n");
    }
}
