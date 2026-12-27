//! A process the host starts for the owner's work, ended together with what it starts in turn.
//!
//! A command seldom works alone: a shell waits for the programs it runs, and cargo for its
//! compilers. Killing only the one the host started would leave the others at work, so each is
//! started in a process group of its own, and the group is what is killed.
use rustix::process::{Pid, Signal, kill_process_group};
use std::{
    io,
    process::{ExitStatus, Stdio},
};
use tokio::process::{Child, ChildStderr, ChildStdout, Command};

/// A process that leads a group of its own, which what it starts belongs to unless it leaves.
///
/// Dropping this before the leader has ended kills the group.
pub(crate) struct ProcessGroup {
    leader: Child,
}

impl ProcessGroup {
    /// Start `command` as the leader, with nothing to read; its output comes on the two pipes.
    pub fn start(mut command: Command) -> io::Result<(Self, ChildStdout, ChildStderr)> {
        let mut leader = command
            .process_group(0)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let (stdout, stderr) = (leader.stdout.take(), leader.stderr.take());
        let group = Self { leader };
        match (stdout, stderr) {
            (Some(stdout), Some(stderr)) => Ok((group, stdout, stderr)),
            _ => Err(io::Error::other("its output is not piped")),
        }
    }

    /// Wait until the leader has ended by itself. What it left in the background goes on.
    pub async fn ended(&mut self) -> io::Result<ExitStatus> {
        self.leader.wait().await
    }

    /// Kill every process in the group, and wait until the leader has ended.
    pub async fn kill(mut self) -> io::Result<()> {
        if let Err(error) = self.signal() {
            // The signal finds no one either when the leader has just ended by itself.
            if self.leader.try_wait()?.is_none() {
                return Err(error);
            }
        }
        self.leader.wait().await?;
        Ok(())
    }

    /// Send the group the signal that kills it.
    ///
    /// Only while the leader has not been waited for: until then no other group gets its number.
    fn signal(&self) -> io::Result<()> {
        let leader = self
            .leader
            .id()
            .and_then(|id| Pid::from_raw(id.cast_signed()));
        leader.map_or(Ok(()), |leader| {
            Ok(kill_process_group(leader, Signal::KILL)?)
        })
    }
}

impl Drop for ProcessGroup {
    fn drop(&mut self) {
        if let Err(error) = self.signal() {
            tracing::debug!(%error, "a process group that was let go of took no signal");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncReadExt;

    /// A shell that waits for a program it runs, once that program runs, and what they write.
    async fn waiting_shell() -> (ProcessGroup, ChildStdout) {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", "(echo up; exec sleep 600); echo the program ended"]);
        let (group, mut stdout, _) = ProcessGroup::start(command).unwrap();
        let mut up = [0; 3];
        stdout.read_exact(&mut up).await.unwrap();
        assert_eq!(&up, b"up\n");
        (group, stdout)
    }

    /// The program holds the pipe as well, so it ends only once both are gone.
    #[tokio::test]
    async fn killing_a_command_or_letting_go_of_it_ends_the_programs_it_runs() {
        for let_go in [false, true] {
            let (group, mut stdout) = waiting_shell().await;
            if let_go {
                drop(group);
            } else {
                group.kill().await.unwrap();
            }
            let mut rest = String::new();
            let read = stdout.read_to_string(&mut rest);
            let limit = std::time::Duration::from_secs(30);
            tokio::time::timeout(limit, read).await.unwrap().unwrap();
            assert_eq!(rest, "", "let go: {let_go}");
        }
    }
}
