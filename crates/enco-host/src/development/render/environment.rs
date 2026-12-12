//! The environment table that status shows: one row per registered variable.
use super::{cell, code, path};
use enco_core::IntentPath;
use enco_kernel::{ENV_TABLE, Variable, VariableValue};

/// The registered variables as a Markdown table, or a sentence when there are none.
pub(super) fn document(variables: &[Variable]) -> String {
    let table = code(&format!("[{}]", ENV_TABLE.name()));
    let configuration = path(&IntentPath::Configuration);
    if variables.is_empty() {
        return format!(
            "No variable is registered under {table} in {configuration}: the shell's commands and plugin builds get what Enco itself runs with.\n"
        );
    }
    let mut out = format!(
        "The shell's commands and plugin builds get these on top of what Enco itself runs with. They are registered under {table} in {configuration}.\n\n| Variable | Given |\n|---|---|\n"
    );
    for Variable { name, value } in variables {
        let given = match value {
            VariableValue::Text(text) => code(text),
            VariableValue::Secret(secret) => format!("the value of secret {}", code(secret)),
            VariableValue::Unset(secret) => {
                format!("nothing: secret {} is not open on this node", code(secret))
            }
        };
        out.push_str(&format!("| {} | {} |\n", code(name.as_str()), cell(&given)));
    }
    out
}
