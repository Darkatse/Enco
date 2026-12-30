//! Refusing to remove what should stay.
//!
//! What counts is where a removal leads, never how dangerous it looks. This catches a slip, such
//! as a variable without a value or a wrong path. It does not stop an Agent that is set on
//! removing something.
//!
//! There are two moments for it. Before a command runs, [`check`] reads its text, so that nothing
//! of a refused command has run. While it runs, the [`stand_in`] for `rm` is given the paths that
//! the shell came to, also in the scripts it starts.
mod call;
mod paths;
mod protected;
pub mod stand_in;
mod syntax;
#[cfg(test)]
mod tests;
mod word;

pub(crate) use protected::ProtectedDirectories;

use call::Call;
use enco_kernel::name_list;
use protected::{Loss, OnDisk};
use std::{borrow::Cow, fmt, path::PathBuf};
use word::Word;

/// Why a removal is refused. A path stands here as it is written, or given to the program.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum Refusal {
    /// Something in the path may be empty, and the path then leads where it should not.
    #[error(
        "with {} empty, `{path}` is {leads_to}. Write every variable in the path as \
         `\"${{NAME:?}}\"`, quotes included, and put the output of a command in a variable first: \
         the command then stops when one is empty.", name_list(.empty)
    )]
    WhenEmpty {
        path: String,
        /// The variables and commands that may be empty, as they are written.
        empty: Vec<String>,
        leads_to: LeadsTo,
    },
    /// The path starts with the output of a command, so the Agent has not seen where it leads.
    #[error("`{path}` is a path you have not read. Print it first, then remove the path it gives.")]
    Unread { path: String },
    /// Removing the path alone loses something protected.
    #[error("`{path}` is {loss}. If you meant another path, correct it. {}", .loss.if_meant())]
    Alone { path: String, loss: Loss },
    /// Removing all the paths given to one call of `program` loses something protected that no one
    /// of them loses alone.
    #[error(
        "the paths given to `{program}` are together {loss}. If you meant another path, correct \
         it. {}", .loss.if_meant()
    )]
    Together { program: String, loss: Loss },
}

/// Where a path leads when something in it is empty.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum LeadsTo {
    /// To something protected.
    Protected(Loss),
    /// To the directory that its last name would be in, and so to everything else there.
    WholeDirectory,
}

impl fmt::Display for LeadsTo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Protected(loss) => write!(f, "{loss}"),
            Self::WholeDirectory => write!(f, "the whole directory it would be in"),
        }
    }
}

/// Refuse `command`, which a shell is to run, when a removal in it leads where it should not.
///
/// Its variables have no value yet. Each is taken for empty, which is where most slips come from,
/// unless it is guarded, as `${name:?}` is. What is not understood is let through.
pub(crate) fn check(command: &str, protected: &ProtectedDirectories) -> Result<(), Refusal> {
    let protected = protected.on_disk();
    let calls = syntax::calls(command);
    calls
        .iter()
        .try_for_each(|words| check_call(words, &protected))
}

/// Refuse the call that `words` make when a path it removes leads where it should not.
fn check_call(words: &[Word<'_>], protected: &OnDisk) -> Result<(), Refusal> {
    let Some(call) = Call::of(words) else {
        return Ok(());
    };
    let removed = call.removed().iter();
    let (written_out, others): (Vec<_>, Vec<_>) = removed.partition(|word| word.is_written_out());
    for word in others {
        check_when_empty(word, protected)?;
    }
    let arguments = written_out.into_iter().map(|word| Argument {
        source: word.source.into(),
        paths: word.paths(protected.user_home()),
    });
    check_together(call.program, &arguments.collect::<Vec<_>>(), protected)
}

/// Refuse `word`, a path in which something may be empty, when it then leads where it should not.
///
/// It is judged alone, for the other paths of its call do not tell where it will lead.
fn check_when_empty(word: &Word<'_>, protected: &OnDisk) -> Result<(), Refusal> {
    let path = word.source.to_owned();
    if word.starts_with_output() {
        return Err(Refusal::Unread { path });
    }
    let paths = word.paths(protected.user_home());
    let (empty, leads_to) = if let Some(loss) = protected.loss(&paths) {
        (word.possibly_empty(), LeadsTo::Protected(loss))
    } else if let Some(empty) = word.vanishing_last_name() {
        // It was to be one thing in a directory, and is all of that directory.
        (empty, LeadsTo::WholeDirectory)
    } else {
        return Ok(());
    };
    Err(Refusal::WhenEmpty {
        path,
        empty: empty.into_iter().map(str::to_owned).collect(),
        leads_to,
    })
}

/// An argument of a call that removes what its arguments lead to.
struct Argument<'c> {
    /// The argument as it is written, or given to the program.
    source: Cow<'c, str>,
    /// The paths it leads to, as far as they are known: with a wildcard, all that it finds.
    paths: Vec<PathBuf>,
}

/// Refuse the call of `program` with these `arguments` when removing all that they lead to loses
/// something protected.
fn check_together(
    program: &str,
    arguments: &[Argument<'_>],
    protected: &OnDisk,
) -> Result<(), Refusal> {
    let paths = arguments.iter().flat_map(|argument| argument.paths.clone());
    let paths: Vec<_> = paths.collect();
    let Some(loss) = protected.loss(&paths) else {
        return Ok(());
    };
    // When one of them alone loses the same, that is the one to correct.
    let alone = arguments
        .iter()
        .find(|argument| protected.loss(&argument.paths).as_ref() == Some(&loss));
    Err(match alone {
        Some(argument) => Refusal::Alone {
            path: argument.source.to_string(),
            loss,
        },
        None => Refusal::Together {
            program: program.to_owned(),
            loss,
        },
    })
}
