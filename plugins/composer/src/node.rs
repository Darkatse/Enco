//! What a note says a node is like: the one the Session is on, or another that introduced itself.
use crate::composer::*;
use crate::{HOME, estimate_tokens, limits::*};

/// A node's README, relative to its home.
const README_FILE: &str = "node/README.md";

/// The machine this Session is on. Without the owner's context it is not named or described.
pub(super) fn here(input: &ComposeInput, omitted: &mut Vec<Omission>) -> String {
    let places = format!(
        "\n- Home: {} ({HOME})\n- Working directory: {}",
        input.home, input.session.working_dir.path
    );
    match &input.owner_context {
        Some(OwnerContext { node, .. }) => {
            let opening = format!("You are on node `{}`", node.name);
            described(&opening, node, &places, input, omitted)
        }
        None => format!("The machine you are on:{places}"),
    }
}

/// Another node, as it introduced itself.
pub(super) fn introduced(
    introduction: &Introduction,
    input: &ComposeInput,
    omitted: &mut Vec<Omission>,
) -> String {
    let Introduction {
        node,
        home,
        working_dir,
    } = introduction;
    let opening = format!("About node `{}`", node.name);
    let places = format!("\n- Home: {home} ({HOME})\n- Default working directory: {working_dir}");
    described(&opening, node, &places, input, omitted)
}

/// `node` after an `opening` that names it, with the `places` to work in there.
///
/// The Agent may read this on another node, so the text calls the node by its name, never "this
/// node".
fn described(
    opening: &str,
    node: &Node,
    places: &str,
    input: &ComposeInput,
    omitted: &mut Vec<Omission>,
) -> String {
    let machine = machine(&node.machine);
    let mut text = format!("{opening}: {machine}.{places}{}", environment(node));
    // Safe mode shows no README, and its prompt says so.
    if input.safe_mode.is_none() {
        text.push_str("\n\n");
        text.push_str(&readme(node, input, omitted));
    }
    text
}

fn machine(machine: &Machine) -> String {
    let Machine {
        system,
        architecture,
        cores,
        memory,
    } = machine;
    let plural = if *cores == 1 { "" } else { "s" };
    let memory = match memory {
        Some(bytes) => format!("{} GB memory", gigabytes(*bytes)),
        None => "memory unknown".into(),
    };
    format!("{system} ({architecture}), {cores} core{plural}, {memory}")
}

/// `bytes` in gigabytes with one decimal, which is left out when it is zero.
fn gigabytes(bytes: u64) -> String {
    const GIGABYTE: u128 = 1 << 30;
    let tenths = (u128::from(bytes) * 10 + GIGABYTE / 2) / GIGABYTE;
    match tenths % 10 {
        0 => (tenths / 10).to_string(),
        tenth => format!("{}.{tenth}", tenths / 10),
    }
}

/// What the commands and builds started on `node` are given beyond what Enco itself runs with.
fn environment(node: &Node) -> String {
    let node_name = &node.name;
    if node.environment.is_empty() {
        return format!(
            "\n- No variables are registered for the commands you run in the shell and for plugin builds, which get what Enco itself runs with; [env] in config.toml registers them for every node, and in node/config.toml for `{node_name}` alone"
        );
    }
    let mut text = format!(
        "\n- Variables set for the commands you run in the shell and for plugin builds, on top of what Enco itself runs with; they are registered under [env] in config.toml for every node, or in node/config.toml for `{node_name}` alone, whose entries win:"
    );
    for Variable { name, value } in &node.environment {
        text.push_str(&match value {
            VariableValue::Text(value) => format!("\n  - {name}={value}"),
            VariableValue::Secret(secret) => {
                format!("\n  - {name}: the value of secret {secret}; where output holds the value as given, [redacted:{secret}] replaces it")
            }
            VariableValue::Unset(secret) => format!(
                "\n  - {name}: not set, because `{node_name}` cannot open secret {secret}; the owner sets it with `enco secret set {secret}`"
            ),
        });
    }
    text
}

/// The README that `node` registers, or why the Agent does not see one.
fn readme(node: &Node, input: &ComposeInput, omitted: &mut Vec<Omission>) -> String {
    let name = &node.name;
    let text = node.readme.as_deref();
    let Some(text) = text.filter(|text| !text.trim().is_empty()) else {
        return format!(
            "`{name}` has no README registered yet. When you learn something about it that you would want to know the next time you work on it, add it to its {HOME}/{README_FILE} and register that with self_apply."
        );
    };
    if estimate_tokens(text) > file_budget(&input.reply.budget) {
        omitted.push(Omission {
            source: format!("readme:{name}"),
            reason: format!("the README exceeds {FILE_PERCENT}% of the context window"),
        });
        return format!(
            "The README of `{name}` ({HOME}/{README_FILE}) is too long to show here. Read what you need in the file, and shorten it so that you see it the next time."
        );
    }
    format!("README of `{name}` ({HOME}/{README_FILE}), written by you or the owner:\n{text}")
}
