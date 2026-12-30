//! A word of a command, before the shell expands it, and where it leads as a path.
use super::paths;
use std::path::{Path, PathBuf};

/// A word of a command.
pub(super) struct Word<'s> {
    /// The word as it is written.
    pub source: &'s str,
    /// The characters in it, without its quotes.
    pub text: String,
    parts: Vec<Part<'s>>,
}

/// A part of a word.
pub(super) enum Part<'s> {
    Character(Character),
    /// A variable, as it is written. Its value may be empty.
    Variable(&'s str),
    /// A command whose output comes in its place, as it is written. The output may be empty.
    Output(&'s str),
    /// A variable with a guard against an empty value: `${name:?}`, at which the shell stops, or
    /// `${name:-default}`. What comes in its place is not known.
    Guarded,
}

/// A character of a word.
#[derive(Clone, Copy)]
pub(super) struct Character {
    pub value: char,
    /// Whether it stands for itself. One that is not quoted may mean something to the shell.
    pub quoted: bool,
}

impl<'s> Word<'s> {
    pub fn new(source: &'s str, parts: Vec<Part<'s>>) -> Self {
        Self {
            source,
            text: characters(&parts)
                .map(|character| character.value)
                .collect(),
            parts,
        }
    }

    /// Whether it starts with the output of a command, so that nothing in it tells where it leads.
    pub fn starts_with_output(&self) -> bool {
        matches!(self.parts.first(), Some(Part::Output(_)))
    }

    /// Whether nothing in it may be empty.
    pub fn is_written_out(&self) -> bool {
        self.possibly_empty().is_empty()
    }

    /// What in it may be empty, as it is written.
    pub fn possibly_empty(&self) -> Vec<&'s str> {
        self.parts.iter().filter_map(Part::possibly_empty).collect()
    }

    /// What its last name is made of, as it is written, when all of that may be empty.
    ///
    /// The path then leads to the directory before that name. None when there is more to the name,
    /// or when no directory is written before it.
    pub fn vanishing_last_name(&self) -> Option<Vec<&'s str>> {
        let is_slash = |part: &Part<'_>| matches!(part, Part::Character(c) if c.is_slash());
        let mut names = self.parts.split(is_slash);
        // A slash behind the last name changes nothing.
        let last = names.rfind(|name| !name.is_empty())?;
        names.next_back()?;
        last.iter().map(Part::possibly_empty).collect()
    }

    /// The absolute paths it leads to when all that may be empty is, with `user_home` for `~`.
    ///
    /// None are known when a part of it is guarded, or when it is relative: where that leads
    /// depends on where the command is by then.
    pub fn paths(&self, user_home: Option<&Path>) -> Vec<PathBuf> {
        let mut parts = self.parts.iter();
        if parts.any(|part| matches!(part, Part::Guarded)) {
            return Vec::new();
        }
        paths::found(characters(&self.parts).collect(), user_home)
    }
}

impl<'s> Part<'s> {
    /// The part as it is written, when it may be empty.
    fn possibly_empty(&self) -> Option<&'s str> {
        match self {
            Self::Variable(source) | Self::Output(source) => Some(source),
            Self::Character(_) | Self::Guarded => None,
        }
    }
}

impl Character {
    pub fn is_slash(self) -> bool {
        self.value == '/'
    }

    pub fn is_wildcard(self) -> bool {
        !self.quoted && matches!(self.value, '*' | '?' | '[')
    }
}

fn characters(parts: &[Part<'_>]) -> impl Iterator<Item = Character> {
    parts.iter().filter_map(|part| match part {
        Part::Character(character) => Some(*character),
        Part::Variable(_) | Part::Output(_) | Part::Guarded => None,
    })
}
