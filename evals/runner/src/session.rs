//! The session that a trial's Enco leads.
//!
//! Enco gives every command it runs a process group of its own, and a command may leave processes
//! in the background. All of them stay in the session, so that is what ends with the trial.
use anyhow::{Context, Error, Result, ensure};
use nix::{
    errno::Errno,
    sys::signal::{Signal, kill},
    unistd::{Pid, getsid, setsid},
};
use std::{ffi::OsString, os::unix::process::CommandExt, path::Path, process::Command};

/// Lead a new session, and run `program` with `args` in place of this process.
///
/// Returns only why it did not.
pub(crate) fn lead(program: &Path, args: &[OsString]) -> Error {
    match setsid() {
        Ok(_) => Error::new(Command::new(program).args(args).exec())
            .context(format!("run {}", program.display())),
        Err(error) => Error::new(error).context("start a session"),
    }
}

/// End the session of `leader`: kill every process in it.
///
/// Fails when they cannot be listed, or one cannot be killed; the rest are killed all the same.
pub(crate) fn end(leader: Pid) -> Result<()> {
    let listed = Command::new("ps").args(["-A", "-o", "pid="]).output();
    let listed = listed.context("list the processes")?;
    ensure!(
        listed.status.success(),
        "list the processes: ps ended with {}",
        listed.status
    );
    let mut ended = Ok(());
    for process in String::from_utf8(listed.stdout)?.split_whitespace() {
        let process = Pid::from_raw(process.parse().context("list the processes")?);
        let killed = getsid(Some(process)).and_then(|session| {
            if session == leader {
                kill(process, Signal::SIGKILL)
            } else {
                Ok(())
            }
        });
        match killed {
            // One that has ended since it was listed is in no session.
            Ok(()) | Err(Errno::ESRCH) => {}
            Err(error) => {
                ended = Err(error).with_context(|| format!("end process {process} of a trial"));
            }
        }
    }
    ended
}
