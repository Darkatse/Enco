//! The process of a command that runs for the Agent, and what it writes.
//!
//! It tells one thing at a time: what the command wrote, or that it has ended. How long to wait for
//! that, and whether to stop the command, is for the caller to decide.
use crate::{
    clock::wait_until, environment::ChildEnvironment, limits::COMMAND_EXIT_GRACE,
    output::OutputPipe, process_group::ProcessGroup,
};
use std::{io, process::ExitStatus};
use tokio::{
    process::{ChildStdout, Command},
    time::Instant,
};

/// A command that was started.
///
/// Dropping this before the command has ended kills it with every program it started.
pub(crate) struct CommandProcess {
    group: ProcessGroup,
    output: OutputPipe<ChildStdout>,
    /// Set once the command itself has ended.
    exited: Option<Exited>,
}

/// The command itself has ended, while its pipe may still be read.
struct Exited {
    status: ExitStatus,
    /// Until when the pipe is read, if something else keeps it open.
    read_until: Instant,
    /// Whether something else still kept it open then.
    left_writing: bool,
}

/// What a command does next.
pub(crate) enum Progress {
    /// It wrote this, which may be nothing yet to show.
    Wrote(String),
    /// It has ended, and all it wrote was told before.
    Ended(Ended),
}

/// How a command ended.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Ended {
    /// Its exit code; none when a signal ended it.
    pub exit_code: Option<i32>,
    /// Whether something it left behind may still write to its output, which is read no more.
    pub left_writing: bool,
}

impl CommandProcess {
    /// Start `command`, which `environment` made.
    pub fn start(command: Command, environment: &ChildEnvironment) -> io::Result<Self> {
        let (group, output) = ProcessGroup::start_on_one_pipe(command)?;
        Ok(Self {
            group,
            output: OutputPipe::new(output, environment.text_stream()),
            exited: None,
        })
    }

    /// Whether the command itself has ended by now; some of what it wrote may be still to come.
    pub fn has_ended(&mut self) -> io::Result<bool> {
        self.group.has_ended()
    }

    /// Kill the command with every program it started. Returns whether it was still running.
    ///
    /// What it wrote and its end still come from [`Self::next`].
    pub fn kill(&mut self) -> io::Result<bool> {
        if self.has_ended()? {
            return Ok(false);
        }
        self.group.kill()?;
        Ok(true)
    }

    /// Wait for what it does next. Dropping the future loses nothing.
    ///
    /// Once the command itself has ended, its pipe is read until it closes, or for a short time when
    /// something the command left behind keeps it open.
    pub async fn next(&mut self) -> io::Result<Progress> {
        loop {
            if let Some(exited) = &self.exited
                && !self.output.is_open()
            {
                return Ok(Progress::Ended(Ended {
                    exit_code: exited.status.code(),
                    left_writing: exited.left_writing,
                }));
            }
            let read_until = self.exited.as_ref().map(|exited| exited.read_until);
            tokio::select! {
                biased;
                () = wait_until(read_until) => {
                    if let Some(exited) = &mut self.exited {
                        exited.left_writing = true;
                    }
                    return Ok(Progress::Wrote(self.output.close()));
                }
                status = self.group.ended(), if self.exited.is_none() => {
                    self.exited = Some(Exited {
                        status: status?,
                        read_until: Instant::now() + COMMAND_EXIT_GRACE,
                        left_writing: false,
                    });
                }
                text = self.output.read(), if self.output.is_open() => {
                    return Ok(Progress::Wrote(text?));
                }
            }
        }
    }
}
