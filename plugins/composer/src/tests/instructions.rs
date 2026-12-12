use super::*;

#[test]
fn standing_instructions_have_independent_budgets_and_keep_their_order() {
    let mut input = input();
    input.owner_instructions = Some("owner ".repeat(3000));
    input.node_instructions = Some("node ".repeat(3000));
    input.profile_instructions = Some("profile ".repeat(3000));
    let plan = reply(&input);
    assert!(plan.omitted.is_empty());
    let sources: Vec<_> = plan
        .items
        .iter()
        .filter_map(|item| match item {
            PlanItem::Message(message) => Some(&message.sources),
            _ => None,
        })
        .flatten()
        .map(|source| source.id.as_str())
        .collect();
    assert_eq!(
        sources,
        [
            "instructions:AGENTS.md",
            "instructions:node/AGENTS.md",
            "instructions:profiles/default.md"
        ]
    );
}

#[test]
fn sessions_without_the_owners_context_are_not_told_where_the_owner_instructions_are() {
    let mut input = input();
    let told = text(&reply(&input));
    assert!(told.contains("/home/enco/AGENTS.md"));
    assert!(told.contains("/home/enco/node/AGENTS.md"));
    input.owner_context = false;
    let text = text(&reply(&input));
    assert!(!text.contains("AGENTS.md"));
    assert!(text.contains("/home/enco/profiles/default.md"));
}

#[test]
fn the_node_is_named_with_what_its_commands_and_builds_are_given() {
    let mut input = input();
    assert!(text(&reply(&input)).contains(
        "\n- Node: mac\n- No variables are registered for the commands you run in the shell"
    ));
    let variable = |name: &str, value| Variable {
        name: name.into(),
        value,
    };
    input.node = Some(Node {
        name: "mac".into(),
        environment: vec![
            variable("PATH", VariableValue::Text("/opt/bin:/usr/bin".into())),
            variable("TOKEN", VariableValue::Secret("service_token".into())),
            variable("OTHER", VariableValue::Unset("other_token".into())),
        ],
    });
    let told = text(&reply(&input));
    assert!(told.contains(
        "they are registered under [env] in config.toml for every node, or in node/config.toml for this node alone, whose entries win:\n  - PATH=/opt/bin:/usr/bin\n  - TOKEN: the value of secret service_token; where output holds the value as given, [redacted:service_token] replaces it\n  - OTHER: not set, because this node cannot open secret other_token; the owner sets it with `enco secret set other_token`"
    ));
    // Without the owner's context the host gives no node, and the prompt names none.
    input.node = None;
    assert!(!text(&reply(&input)).contains("Node:"));
}
