//! Wording that several messages share.
use enco_core::{ContextPlan, NodeName, NodeRef};
use serde_json::{Map, Value};
use std::borrow::Cow;

/// `names` as one phrase: "`a`", "`a` and `b`", or "`a`, `b` and `c`".
pub(crate) fn names<'a>(names: impl IntoIterator<Item = &'a str>) -> String {
    let names: Vec<_> = names.into_iter().map(|name| format!("`{name}`")).collect();
    match names.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => names.concat(),
    }
}

/// That the Space has no node called `name`, with those it has besides this one, `others`.
pub(crate) fn unknown_node(name: &str, others: &[NodeRef]) -> String {
    let known = names(others.iter().map(|other| other.name.as_str()));
    let known = match others.len() {
        0 => "It has no other node now.".into(),
        1 => format!("Its other node is {known}."),
        _ => format!("Its other nodes are {known}."),
    };
    format!("Your Space has no node named `{name}`. {known}")
}

/// That the node `here`, where the Session is, cannot ask the node `there` for anything now.
pub(crate) fn not_connected(here: &NodeName, there: &NodeName) -> String {
    format!("`{here}` is not connected with `{there}` now")
}

/// The words of `texts`, joined by single spaces, on one line of at most `max` characters, which
/// ends in `…` when it is cut.
///
/// No more is read than the line takes, however long the texts are.
pub fn one_line<'a>(texts: impl IntoIterator<Item = &'a str>, max: usize) -> String {
    let words = texts
        .into_iter()
        .flat_map(str::split_whitespace)
        .enumerate();
    let mut chars = words
        .flat_map(|(index, word)| (index > 0).then_some(' ').into_iter().chain(word.chars()))
        .peekable();
    let mut line: String = chars.by_ref().take(max).collect();
    if chars.peek().is_some() {
        line.pop();
        line.push('…');
    }
    line
}

/// What a call of `tool` was given for each argument the tool requires, in the order in which
/// `plan` lists them; what else it was given is left out.
pub fn required_arguments<'a>(
    plan: &ContextPlan,
    tool: &str,
    arguments: &'a Map<String, Value>,
) -> Vec<Cow<'a, str>> {
    let disclosed = plan.disclosed(tool);
    let required = disclosed.and_then(|tool| tool.input_schema.get("required")?.as_array());
    let names = required.into_iter().flatten().filter_map(Value::as_str);
    let given = names.filter_map(|name| arguments.get(name));
    given
        .map(|value| match value {
            Value::String(text) => Cow::Borrowed(text.as_str()),
            other => Cow::Owned(other.to_string()),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use enco_core::{DisclosedTool, Effect};
    use serde_json::json;

    #[test]
    fn a_call_is_told_by_its_required_arguments_in_their_order_on_one_line() {
        let plan = |required: Value| ContextPlan {
            items: vec![],
            tools: vec![DisclosedTool {
                name: "write".into(),
                description: String::new(),
                input_schema: json!({ "required": required }),
                effect: Effect::SideEffect,
            }],
            max_output_tokens: std::num::NonZeroU32::MIN,
            omitted: vec![],
        };
        let arguments = json!({
            "content": "fn main() {}\n".repeat(10),
            "path": "src/main.rs",
            "timeout_ms": 5,
        });
        let arguments = arguments.as_object().unwrap();
        let written = required_arguments(&plan(json!(["path", "content"])), "write", arguments);
        let line = one_line(written.iter().map(AsRef::as_ref), 60);
        assert!(line.starts_with("src/main.rs fn main() {} fn main"));
        assert_eq!(line.chars().count(), 60);
        assert!(line.ends_with('…'));
        assert!(required_arguments(&plan(json!([])), "write", arguments).is_empty());
    }
}
