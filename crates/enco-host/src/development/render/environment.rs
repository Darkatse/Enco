//! The environment table that status shows: one row per variable in effect on the node.
use super::{cell, code, path};
use enco_core::{IntentPath, NodeUnit, Scope};
use enco_kernel::{ENV_TABLE, Variable, VariableValue};

/// The variables in effect as a Markdown table, or a sentence when there are none.
pub(super) fn document(variables: &[Variable]) -> String {
    let table = code(&format!("[{}]", ENV_TABLE.name()));
    let shared = path(&IntentPath::Configuration);
    let own = path(&IntentPath::Node(NodeUnit::Configuration));
    let files = format!(
        "{table} in {shared}, for every node, or in {own}, for this node alone, whose entries win"
    );
    if variables.is_empty() {
        return format!(
            "No variable is registered under {files}: the shell's commands and plugin builds get what Enco itself runs with.\n"
        );
    }
    let mut out = format!(
        "The shell's commands and plugin builds get these on top of what Enco itself runs with. They are registered under {files}.\n\n| Variable | Given | Registered in |\n|---|---|---|\n"
    );
    for Variable {
        name,
        value,
        origin,
    } in variables
    {
        let given = match value {
            VariableValue::Text(text) => code(text),
            VariableValue::Secret(secret) => format!("the value of secret {}", code(secret)),
            VariableValue::Unset(secret) => {
                format!("nothing: secret {} is not open on this node", code(secret))
            }
        };
        let file = match origin {
            Scope::Space => &shared,
            Scope::Node => &own,
        };
        out.push_str(&format!(
            "| {} | {} | {file} |\n",
            code(name.as_str()),
            cell(&given)
        ));
    }
    out
}
