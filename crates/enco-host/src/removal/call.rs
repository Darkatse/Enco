//! What a call removes: one of `rm`, or of `find` with `-delete`, also through `sudo`.
use super::word::Word;

/// A program, and what it is given when it is called.
pub(super) struct Call<'w, 's> {
    /// Its name alone: `rm` for `/bin/rm`.
    pub program: &'w str,
    arguments: &'w [Word<'s>],
}

impl<'w, 's> Call<'w, 's> {
    /// The call that `words` make; none when there is no program in it.
    ///
    /// A call of `sudo` counts as the call that it makes in turn. No other program that starts one
    /// is seen through.
    pub fn of(words: &'w [Word<'s>]) -> Option<Self> {
        let (name, arguments) = words.split_first()?;
        let name = &*name.text;
        match name.rsplit_once('/').map_or(name, |(_, name)| name) {
            "sudo" => Self::of(started_by_sudo(arguments)?),
            program => Some(Self { program, arguments }),
        }
    }

    /// The paths it removes, with what is in them: all of its arguments, or none.
    ///
    /// Options are not told apart from paths. As a path, `-rf` leads nowhere.
    pub fn removed(&self) -> &'w [Word<'s>] {
        match self.program {
            "rm" => self.arguments,
            "find" if deletes_everything(self.arguments) => self.arguments,
            _ => &[],
        }
    }
}

/// The options of `sudo` that take a value.
const SUDO_OPTIONS_WITH_VALUE: [char; 11] = ['C', 'D', 'R', 'T', 'U', 'g', 'h', 'p', 'r', 't', 'u'];

/// The call that `sudo` makes when it is given `words`: the program it starts, with its arguments.
///
/// What stands behind that program is never one itself, as in `sudo docker rm`.
fn started_by_sudo<'w, 's>(mut words: &'w [Word<'s>]) -> Option<&'w [Word<'s>]> {
    loop {
        let (word, rest) = words.split_first()?;
        words = match option_letters(&word.text) {
            // An option that takes a value has it in the rest of the word, or in the next one.
            Some(letters) => match letters.find(SUDO_OPTIONS_WITH_VALUE) {
                Some(option) if option + 1 == letters.len() => rest.get(1..)?,
                _ => rest,
            },
            // A long option has its value behind `=`.
            None if word.text.starts_with("--") || is_assignment(&word.text) => rest,
            None => return Some(words),
        }
    }
}

/// Whether `word` sets a variable, as `sudo` takes them before the program: `NAME=value`.
fn is_assignment(word: &str) -> bool {
    let name = word.split_once('=').map(|(name, _)| name);
    name.is_some_and(|name| name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
}

/// The letters of `word` when it is one or more short options.
fn option_letters(word: &str) -> Option<&str> {
    let letters = word.strip_prefix('-')?;
    (!letters.is_empty() && !letters.starts_with('-')).then_some(letters)
}

/// Whether `find` deletes all there is in the paths it is given with these `arguments`.
///
/// One that looks for something in particular, by a name or a time for example, deletes only some
/// of that.
fn deletes_everything(arguments: &[Word<'_>]) -> bool {
    /// The conditions that leave `find` with everything, or with everything of a kind.
    const EVERYTHING: [&str; 10] = [
        "-delete",
        "-depth",
        "-ls",
        "-maxdepth",
        "-mindepth",
        "-mount",
        "-print",
        "-print0",
        "-type",
        "-xdev",
    ];
    // The options it takes before the paths look for nothing either.
    let is_option = |word: &str| {
        let letters = option_letters(word);
        letters.is_some_and(|letters| letters.chars().all(|c| "HLPEXdsx".contains(c)))
    };
    let words = arguments.iter().map(|word| &*word.text);
    let mut conditions = words.filter(|word| word.starts_with('-'));
    let deletes = conditions.clone().any(|word| word == "-delete");
    deletes && conditions.all(|word| EVERYTHING.contains(&word) || is_option(word))
}
