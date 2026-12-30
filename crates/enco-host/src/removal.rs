//! Refusing a command that would remove what should stay, before any of it runs.
//!
//! What counts is where a removal leads, never how dangerous it looks. This catches a slip, such
//! as a variable without a value or a wrong path. It does not stop an Agent that is set on
//! removing something.
mod call;
mod paths;
mod protected;
mod syntax;
#[cfg(test)]
mod tests;
mod word;

pub(crate) use protected::ProtectedDirectories;

use call::Call;
use enco_kernel::name_list;
use protected::Loss;
use std::fmt;
use word::Word;

/// Why a command is refused. A path stands here as it is written in the command.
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
    /// The path is written out, and removing it loses something protected.
    #[error("`{path}` is {loss}. If you meant another path, correct it. {}", .loss.if_meant())]
    WrittenOut { path: String, loss: Loss },
    /// The paths given to one call of `program` are written out. Removing all of them loses
    /// something protected, and removing any one of them does not.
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
    let calls = syntax::calls(command);
    calls
        .iter()
        .try_for_each(|words| check_call(words, protected))
}

/// Refuse the call that `words` make when a path it removes leads where it should not.
fn check_call(words: &[Word<'_>], protected: &ProtectedDirectories) -> Result<(), Refusal> {
    let Some(call) = Call::of(words) else {
        return Ok(());
    };
    let removed = call.removed().iter();
    let (written_out, others): (Vec<_>, Vec<_>) = removed.partition(|word| word.is_written_out());
    for word in others {
        check_when_empty(word, protected)?;
    }
    check_written_out(call.program, &written_out, protected)
}

/// Refuse `word`, a path in which something may be empty, when it then leads where it should not.
///
/// It is judged alone, for the other paths of its call do not tell where it will lead.
fn check_when_empty(word: &Word<'_>, protected: &ProtectedDirectories) -> Result<(), Refusal> {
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

/// Refuse `words`, the paths written out in one call of `program`, when removing all of them loses
/// something protected.
fn check_written_out(
    program: &str,
    words: &[&Word<'_>],
    protected: &ProtectedDirectories,
) -> Result<(), Refusal> {
    let paths = words.iter().map(|word| word.paths(protected.user_home()));
    let paths: Vec<_> = paths.collect();
    let Some(together) = protected.loss(&paths.concat()) else {
        return Ok(());
    };
    // When one of them alone is enough, that is the one to correct.
    let mut each = words.iter().zip(&paths);
    let alone = each.find_map(|(word, paths)| Some((word, protected.loss(paths)?)));
    Err(match alone {
        Some((word, loss)) => Refusal::WrittenOut {
            path: word.source.to_owned(),
            loss,
        },
        None => Refusal::Together {
            program: program.to_owned(),
            loss: together,
        },
    })
}
