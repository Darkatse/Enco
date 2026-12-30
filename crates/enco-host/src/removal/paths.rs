//! The paths that the shell makes of a word: a home directory for `~`, and what a wildcard finds.
use super::{
    protected::{is_hidden, names_in},
    word::Character,
};
use globset::{GlobBuilder, GlobMatcher};
use std::path::{Path, PathBuf};

/// The absolute paths that `characters` lead to, with `user_home` for `~`; none for a relative path.
///
/// A wildcard counts in the last name alone, so that one directory is read and no more. Before
/// that it is read as part of a name, which no directory has.
pub(super) fn found(characters: Vec<Character>, user_home: Option<&Path>) -> Vec<PathBuf> {
    let path = with_user_home(characters, user_home);
    if !path.first().is_some_and(|first| first.is_slash()) {
        return Vec::new();
    }
    if !path.iter().any(|character| character.is_wildcard()) {
        return vec![text(&path).into()];
    }
    let end = path.iter().rposition(|character| !character.is_slash());
    let (path, slashes) = path.split_at(end.map_or(0, |last| last + 1));
    let start = path.iter().rposition(|character| character.is_slash());
    let (directory, pattern) = path.split_at(start.map_or(0, |slash| slash + 1));
    let found = matching(Path::new(&text(directory)), pattern);
    if slashes.is_empty() {
        return found;
    }
    // With a slash behind it a wildcard finds directories alone, each with the slash.
    let directories = found.into_iter().filter(|path| path.is_dir());
    directories.map(|path| path.join("")).collect()
}

/// `path` with `user_home` in place of a `~` that stands for it.
fn with_user_home(path: Vec<Character>, user_home: Option<&Path>) -> Vec<Character> {
    let Some(user_home) = user_home.and_then(Path::to_str) else {
        return path;
    };
    match path.as_slice() {
        [tilde, rest @ ..]
            if tilde.value == '~'
                && !tilde.quoted
                && rest.first().is_none_or(|next| next.is_slash()) =>
        {
            let user_home = user_home.chars().map(|value| Character {
                value,
                quoted: true,
            });
            user_home.chain(rest.iter().copied()).collect()
        }
        _ => path,
    }
}

/// The paths in `directory` whose names match `pattern`, a hidden one only when the pattern itself
/// starts with a dot.
fn matching(directory: &Path, pattern: &[Character]) -> Vec<PathBuf> {
    let Some(matcher) = matcher(pattern) else {
        return Vec::new();
    };
    let hidden = pattern.first().is_some_and(|first| first.value == '.');
    let names = names_in(directory).into_iter();
    let matching = names.filter(|name| is_hidden(name) == hidden && matcher.is_match(name));
    matching.map(|name| directory.join(name)).collect()
}

/// `pattern` as a matcher of names; none for one that is no pattern, which finds nothing.
fn matcher(pattern: &[Character]) -> Option<GlobMatcher> {
    let mut glob = String::new();
    for character in pattern {
        // The matcher would read a choice in braces, which the shell takes apart before it looks
        // for names.
        if character.quoted || matches!(character.value, '{' | '}') {
            glob.push('\\');
        }
        glob.push(character.value);
    }
    let glob = GlobBuilder::new(&glob).backslash_escape(true).build();
    Some(glob.ok()?.compile_matcher())
}

fn text(characters: &[Character]) -> String {
    characters.iter().map(|character| character.value).collect()
}
