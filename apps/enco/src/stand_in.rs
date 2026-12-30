//! This program as the `rm` that the commands of the Agent find first.
use anyhow::{Context, Result};
use enco_host::stand_in::{self, NAME};
use std::{
    convert::Infallible,
    env,
    ffi::{OsStr, OsString},
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};

/// What the program is given when it is called as the stand-in; none when it is called as `enco`.
pub(crate) fn arguments() -> Option<Vec<OsString>> {
    let mut given = env::args_os();
    let called = given.next()?;
    (Path::new(&called).file_name() == Some(OsStr::new(NAME))).then(|| given.collect())
}

/// Do what `rm` does with `arguments`, unless that loses something protected.
///
/// It comes back only when nothing was removed, having said why.
#[expect(
    clippy::print_stderr,
    reason = "`rm` says on standard error why it did not do as asked"
)]
pub(crate) fn run(arguments: &[OsString]) -> ExitCode {
    let Err(reason) = give_way(arguments);
    eprintln!("{NAME}: nothing was removed: {reason:#}");
    ExitCode::FAILURE
}

/// Become the real `rm`, unless `arguments` name something that must stay.
fn give_way(arguments: &[OsString]) -> Result<Infallible> {
    // Without the variable no command of the Agent called this, and there is nothing to go by.
    if let Some(protected) = env::var_os(stand_in::VARIABLE) {
        stand_in::check(arguments, &protected)?;
    }
    let path = path_without_this().context("take the stand-in out of `PATH`")?;
    let error = Command::new(NAME).env("PATH", path).args(arguments).exec();
    Err(error).with_context(|| format!("start the real `{NAME}`"))
}

/// `PATH` without the directories where `rm` is this program.
///
/// By the same name the system then finds the `rm` that it would have found without them. That may
/// be the stand-in of another version of Enco, which takes itself out in turn.
fn path_without_this() -> Result<OsString> {
    let this = env::current_exe()?.canonicalize()?;
    let is_this = |directory: &PathBuf| {
        let program = directory.join(NAME).canonicalize();
        program.is_ok_and(|program| program == this)
    };
    let path = env::var_os("PATH").unwrap_or_default();
    let others = env::split_paths(&path).filter(|directory| !is_this(directory));
    Ok(env::join_paths(others)?)
}
