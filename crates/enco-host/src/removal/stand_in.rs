//! The `rm` that a command finds before the real one, and that only gives way to it when nothing
//! protected would be lost.
//!
//! It is Enco's own program, called by the name `rm` through a link. This module holds what the
//! daemon and that program agree on; giving way to the real `rm` is left to the program.
use super::{Argument, Refusal, check_together, protected::ProtectedDirectories};
use crate::environment::ChildEnvironment;
use enco_core::Home;
use std::{
    error::Error,
    ffi::{OsStr, OsString},
    io,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
};
use tokio::process::Command;

/// The name the program is called by when it is the stand-in.
pub const NAME: &str = "rm";

/// The environment variable that tells the stand-in which directories are protected.
///
/// The stand-in does not go by `HOME` and `ENCO_HOME`: a command may well change them, to try
/// something in another home and then remove that.
pub const VARIABLE: &str = "ENCO_PROTECTED_DIRECTORIES";

/// The directory in `home` where a command finds the stand-in.
fn directory(home: &Home) -> PathBuf {
    home.data().join("bin")
}

/// Put the stand-in in `home`: a link to `program`, which is Enco's.
///
/// A link that is there already is replaced, for the program may have moved.
pub async fn place(home: &Home, program: &Path) -> io::Result<()> {
    let directory = directory(home);
    tokio::fs::create_dir_all(&directory).await?;
    let link = directory.join(NAME);
    if let Err(error) = tokio::fs::remove_file(&link).await
        && error.kind() != io::ErrorKind::NotFound
    {
        return Err(error);
    }
    tokio::fs::symlink(program, link).await
}

/// A shell that runs `command` with the variables of `environment`, and finds the stand-in before
/// the real `rm`.
pub(crate) fn shell_with_it(
    environment: &ChildEnvironment,
    command: &str,
    protected: &ProtectedDirectories,
) -> serde_json::Result<Command> {
    // The `PATH` that the command gets may be one the host inherited, which only a shell reads.
    const STAND_IN_FIRST: &str = r#"PATH="$1:$PATH"; export PATH; exec /bin/sh -c "$2""#;
    // By its path, so that a registered `PATH` without it leaves the shell to repair with.
    let mut shell = environment.command("/bin/sh");
    shell
        .args(["-c", STAND_IN_FIRST, "sh"])
        .arg(directory(&protected.enco_home))
        .arg(command)
        .env(VARIABLE, serde_json::to_string(protected)?);
    Ok(shell)
}

/// Refuse to remove what `arguments` name, as they are given to `rm`, when that loses something
/// protected.
///
/// `protected` is the value of [`VARIABLE`]. The error says why, in words for the Agent.
pub fn check(
    arguments: &[OsString],
    protected: &OsStr,
) -> Result<(), impl Error + Send + Sync + 'static> {
    let protected: ProtectedDirectories =
        serde_json::from_slice(protected.as_bytes()).map_err(Stop::Unreadable)?;
    // As in the text of a command, options are not told apart from paths.
    let arguments = arguments.iter().map(|argument| Argument {
        source: argument.to_string_lossy(),
        paths: vec![argument.into()],
    });
    let arguments: Vec<_> = arguments.collect();
    check_together(NAME, &arguments, &protected.on_disk()).map_err(Stop::Refused)
}

/// Why the stand-in does not give way.
#[derive(Debug, thiserror::Error)]
enum Stop {
    #[error("{VARIABLE}, which Enco sets, cannot be read: {0}")]
    Unreadable(serde_json::Error),
    #[error(transparent)]
    Refused(Refusal),
}
