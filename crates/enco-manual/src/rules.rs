//! The rules about wording that a machine can check; whether the words are good is left to review.
//!
//! They apply to every doc a manual prints: the navigation manual, which shows private items too,
//! decides which. That every public item has docs is the compiler's to check, by `missing_docs`.
use crate::{navigation, render::View, text};
use rustdoc_types::Crate;
use std::{cell::RefCell, collections::BTreeSet, path::PathBuf};

/// The longest first paragraph that still reads as one line of an index.
pub const SUMMARY_CHARS: usize = 160;

/// Words that say nothing about an item, left out when comparing a summary with the item's name.
const FILLER: [&str; 24] = [
    "a", "all", "an", "and", "any", "are", "as", "at", "be", "by", "each", "for", "from", "in",
    "is", "it", "its", "of", "on", "one", "or", "that", "the", "to",
];

/// Placeholders for work that belongs in the roadmap or a plan rather than in docs.
const PLACEHOLDERS: [&str; 4] = ["TODO", "FIXME", "XXX", "TBD"];

/// One broken rule, with where the item is declared.
#[derive(Debug, Clone)]
pub struct Problem {
    /// The source file, as rustdoc names it.
    pub file: PathBuf,
    /// The line the item starts on.
    pub line: usize,
    /// The item's name.
    pub item: String,
    /// What is wrong and what to do, in one sentence.
    pub message: String,
}

pub(crate) fn check(krate: &Crate) -> Vec<Problem> {
    let printed = RefCell::new(BTreeSet::new());
    navigation::render(&View {
        krate,
        navigation: true,
        prefix: "",
        here: None,
        printed: Some(&printed),
    });
    let printed = printed.into_inner();
    let mut problems = Vec::new();
    for item in krate.index.values().filter(|item| item.crate_id == 0) {
        let (Some(span), Some(docs)) = (&item.span, &item.docs) else {
            continue;
        };
        if !printed.contains(&item.id) {
            continue;
        }
        let summary = text::summary(Some(docs), &item.links);
        for message in breaks(item.name.as_deref(), docs, &summary) {
            problems.push(Problem {
                file: span.filename.clone(),
                line: span.begin.0,
                item: item.name.clone().unwrap_or_default(),
                message,
            });
        }
    }
    problems.sort_by(|a, b| (&a.file, a.line).cmp(&(&b.file, b.line)));
    problems
}

/// What is wrong with a doc comment, given its first paragraph as readers see it, each with what to
/// do about it.
///
/// The first paragraph is longer than [`SUMMARY_CHARS`] or only repeats words of the item's name, or
/// the docs leave a placeholder for later work.
pub(crate) fn breaks(name: Option<&str>, docs: &str, summary: &str) -> Vec<String> {
    let mut broken = Vec::new();
    let length = summary.chars().count();
    if length > SUMMARY_CHARS {
        broken.push(format!(
            "the first paragraph has {length} characters; an index shows it on one line, \
             so keep it within {SUMMARY_CHARS} and move the rest to a later paragraph"
        ));
    }
    if name.is_some_and(|name| restates(summary, name)) {
        broken.push("the first paragraph only repeats the name; say what the name does not".into());
    }
    if let Some(placeholder) = docs
        .split(|c: char| !c.is_ascii_alphanumeric())
        .find(|word| PLACEHOLDERS.contains(word))
    {
        broken.push(format!(
            "the docs leave `{placeholder}`; record the work in the roadmap or a plan"
        ));
    }
    broken
}

/// Whether every meaningful word of `summary` is already a word of `name`.
fn restates(summary: &str, name: &str) -> bool {
    let named = words(name);
    words(summary)
        .iter()
        .filter(|word| !FILLER.contains(&word.as_str()))
        .all(|word| named.contains(word))
}

/// Lowercase words, splitting `snake_case` and `CamelCase` as well as spaces and punctuation.
fn words(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut previous_lower = false;
    for c in text.chars() {
        if !c.is_alphanumeric() {
            words.extend((!current.is_empty()).then(|| std::mem::take(&mut current)));
            previous_lower = false;
            continue;
        }
        if c.is_uppercase() && previous_lower {
            words.push(std::mem::take(&mut current));
        }
        previous_lower = c.is_lowercase() || c.is_ascii_digit();
        current.extend(c.to_lowercase());
    }
    words.extend((!current.is_empty()).then_some(current));
    words
}

#[cfg(test)]
mod tests {
    use super::restates;

    #[test]
    fn a_summary_restates_its_name_only_when_it_adds_no_word() {
        assert!(restates("The plugin.", "plugin"));
        assert!(restates("Plugin name.", "PluginName"));
        assert!(!restates("Plugin source directory.", "name"));
        assert!(!restates("The plugin this result is for.", "plugin"));
    }
}
