//! What a call gives, checked against the definition of its tool: the node it names, and what is
//! for the tool itself.
use enco_core::*;
use serde::Deserialize;
use serde_json::{Map, Value};

/// What a call gives.
#[derive(Deserialize)]
pub(crate) struct CallArguments {
    /// The node to run on, by name, as the call says; none when it names none.
    pub node: Option<String>,
    /// What is for the tool itself.
    #[serde(flatten)]
    pub for_tool: Map<String, Value>,
}

/// `spec`, whose calls may also name the [`CallArguments::node`] to run on.
///
/// Fails when the tool has an argument of that name itself.
pub(crate) fn with_node(spec: &ToolSpec) -> Result<ToolSpec, SchemaError> {
    let input_schema = spec.input_schema.clone().with_text(
        "node",
        "Another node to run this on, by name, as if you were there; omit to run it here.",
    )?;
    Ok(ToolSpec {
        input_schema,
        ..spec.clone()
    })
}

/// The arguments of `call`, once they fit `spec`.
pub(crate) fn checked(spec: &ToolSpec, call: &ToolCall) -> Result<Map<String, Value>, Failure> {
    let invalid = |message| Failure {
        code: code::TOOL_INVALID_ARGUMENTS.into(),
        message,
        retryable: false,
    };
    match Arguments::parse(&call.arguments) {
        Arguments::Object(arguments) => spec
            .input_schema
            .accept(arguments)
            .map_err(|error| invalid(format!("invalid arguments for `{}`: {error}", call.name))),
        Arguments::Invalid { raw } => Err(invalid(format!(
            "arguments must be a JSON object; received: {}",
            raw.chars().take(200).collect::<String>()
        ))),
    }
}
