//! Literal text in the Markdown that Enco writes: code spans, fences, table cells and quoted data.
//!
//! Each function keeps the text it is given from ending the span, fence or cell it sits in.
use enco_core::{IntentPath, Scope};
use std::path::Path;

/// `text` as quoted data, written as a JSON string.
pub(crate) fn quoted(text: &str) -> String {
    serde_json::Value::from(text).to_string()
}

/// The shortest run of backticks longer than any run inside `text`, at least `minimum` long.
pub(crate) fn fence(text: &str, minimum: usize) -> String {
    let longest = text
        .split(|character| character != '`')
        .map(str::len)
        .max()
        .unwrap_or(0);
    "`".repeat((longest + 1).max(minimum))
}

/// `text` as literal text; Markdown has no empty code span, so empty text is `""`.
pub(crate) fn code(text: &str) -> String {
    if text.is_empty() {
        return "\"\"".into();
    }
    let fence = fence(text, 1);
    if fence.len() == 1 {
        format!("{fence}{text}{fence}")
    } else {
        format!("{fence} {text} {fence}")
    }
}

/// A path in the home as literal text.
pub(crate) fn path(value: &IntentPath) -> String {
    code(&value.to_string())
}

/// The table `name` of the configuration of `scope`, with the file it is in.
pub(crate) fn table_of(scope: Scope, name: &str) -> String {
    format!(
        "{} in {}",
        code(&format!("[{name}]")),
        path(&scope.configuration())
    )
}

/// A path on this machine as literal text.
pub(crate) fn location(value: &Path) -> String {
    code(&value.display().to_string())
}

/// `text` inside one table cell.
pub(crate) fn cell(text: &str) -> String {
    text.replace('|', "\\|").replace('\n', "<br>")
}
