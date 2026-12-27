//! The status tells where the Session is and what stands around it, apart from the head.
use super::{
    delegation::{call, child},
    roam::recorded,
    *,
};

/// The text of the latest note `plan` has on the fact `id`, and its place among the items.
fn note<'a>(plan: &'a Plan, id: &str) -> Option<(usize, &'a str)> {
    plan.items
        .iter()
        .enumerate()
        .rev()
        .find_map(|(index, item)| match item {
            PlanItem::Message(message) if message.sources.iter().any(|source| source.id == id) => {
                Some((index, message.text.as_str()))
            }
            _ => None,
        })
}

fn told<'a>(plan: &'a Plan, id: &str) -> &'a str {
    note(plan, id).unwrap().1
}

/// The place of the Log item at `seq`.
fn place(plan: &Plan, seq: u64) -> usize {
    plan.items
        .iter()
        .position(|item| matches!(item, PlanItem::Log(reference) if reference.pos == pos(seq)))
        .unwrap()
}

fn cannot_run(plugin: &str) -> UnavailablePlugin {
    UnavailablePlugin {
        plugin: plugin.into(),
        failure: enco_sdk::protocol::failure("plugin.unavailable", "no secret here", false),
    }
}

#[test]
fn another_node_changes_the_status_and_leaves_the_request_before_it_as_it_was() {
    let mut input = input();
    input.transcript.items = vec![incoming(1, "2026-10-02T14:00:00Z", "start")];
    let first = reply(&input);

    input.home = "/Users/owner/.enco".into();
    input.session.working_dir.path = "/Users/owner/.enco/workspace".into();
    owner(&mut input).node = Node {
        environment: vec![Variable {
            name: "PATH".into(),
            value: VariableValue::Text("/opt/bin".into()),
        }],
        readme: Some("Xcode is installed.".into()),
        ..node("studio")
    };
    input.unavailable.push(cannot_run("web"));
    input.transcript.items.extend(call(2));
    input.previous = Some(first.clone());
    let moved = reply(&input);
    assert!(moved.items.starts_with(&first.items));
    // The Run goes on after its call, and the new node is told last.
    let (at, text) = note(&moved, "node").unwrap();
    assert!(at > place(&moved, 3));
    for fact in [
        "`studio`: macOS (arm64), 10 cores, 32 GB memory.",
        "/Users/owner/.enco ($ENCO_HOME)",
        "/Users/owner/.enco/workspace",
        "PATH=/opt/bin",
        "Xcode is installed.",
    ] {
        assert!(text.contains(fact), "{text}");
    }
    assert!(told(&moved, "plugins").contains("no secret here"));

    // What stands as it was told is not told again.
    input.previous = Some(moved.clone());
    input.transcript.items.extend(call(4));
    assert_eq!(reply(&input).items.len(), moved.items.len() + 2);
}

#[test]
fn a_rewritten_request_tells_the_status_after_the_agents_last_work_and_before_what_arrived() {
    let mut input = input();
    input.children.push(child());
    input.transcript.items = vec![incoming(1, "2026-10-02T14:00:00Z", "start")];
    input.transcript.items.extend(call(2));
    let continued = reply(&input);
    for id in ["node", "children"] {
        assert!(note(&continued, id).unwrap().0 > place(&continued, 3));
    }

    // Two inputs wait, the first of them since a Run that failed.
    for seq in [4, 5] {
        let item = incoming(seq, "2026-10-02T15:00:00Z", "more");
        input.transcript.items.push(item);
    }
    let answered = reply(&input);
    for id in ["node", "children"] {
        let (at, _) = note(&answered, id).unwrap();
        assert!(place(&answered, 3) < at && at < place(&answered, 4));
    }
}

#[test]
fn a_node_without_a_readme_asks_for_one_and_one_too_long_is_left_out_with_where_it_is() {
    let mut input = input();
    assert!(told(&reply(&input), "node").contains("`mac` has no README registered yet."));

    owner(&mut input).node.readme = Some("n".repeat(40_000));
    let plan = reply(&input);
    let text = told(&plan, "node");
    assert!(text.contains("too long to show here") && !text.contains("nnn"));
    assert!(
        plan.omitted
            .iter()
            .any(|omitted| omitted.source == "readme:mac")
    );
}

#[test]
fn a_session_without_the_owners_context_is_told_its_directories_alone() {
    let mut input = input();
    input.owner_context = None;
    let plan = reply(&input);
    assert_eq!(
        told(&plan, "node"),
        "The machine you are on:\n- Home: /home/enco ($ENCO_HOME)\n- Working directory: /enco/workspace"
    );
    assert!(!text(&plan).contains("your Space"));
}

/// A node that introduced itself is told on the entry that says so, in the words the Agent reads of
/// the node it is on, and its README is no part of the request in safe mode either.
#[test]
fn a_node_that_introduced_itself_is_told_as_the_one_the_session_is_on() {
    let mut input = input();
    owner(&mut input).node = Node {
        readme: Some("Mail runs here.".into()),
        ..node("vps")
    };
    let studio = Node {
        environment: vec![Variable {
            name: "PATH".into(),
            value: VariableValue::Text("/opt/bin".into()),
        }],
        readme: Some("Xcode is installed.".into()),
        ..node("studio")
    };
    let introduction = Introduction {
        node: studio.clone(),
        home: "/Users/owner/.enco".into(),
        working_dir: "/Users/owner/.enco/workspace".into(),
    };
    input.transcript.items = call(1).into();
    let introduced = TranscriptFact::NodeIntroduced(introduction);
    input.transcript.items.push(recorded(3, introduced));
    let plan = reply(&input);
    let told_of = note_on(&plan, 3);
    let (opening, rest) = told_of
        .split_once("\n- Default working directory: ")
        .unwrap();
    assert_eq!(
        opening,
        "About node `studio`: macOS (arm64), 10 cores, 32 GB memory.\n- Home: /Users/owner/.enco ($ENCO_HOME)"
    );

    owner(&mut input).node = studio;
    input.session.working_dir.path = "/Users/owner/.enco/workspace".into();
    let there = reply(&input);
    let (_, same) = told(&there, "node")
        .split_once("\n- Working directory: ")
        .unwrap();
    assert_eq!(rest, same);
    assert!(rest.ends_with("written by you or the owner:\nXcode is installed."));

    input.safe_mode = Some(SafeMode::Owner);
    let repairing = reply(&input);
    assert!(note_on(&repairing, 3).starts_with("About node `studio`"));
    assert!(!note_on(&repairing, 3).contains("Xcode"));
}

#[test]
fn the_variables_registered_for_the_node_are_told_without_a_secrets_value() {
    let mut input = input();
    assert!(
        told(&reply(&input), "node").contains("\n- No variables are registered for the commands")
    );
    let variable = |name: &str, value| Variable {
        name: name.into(),
        value,
    };
    owner(&mut input).node.environment = vec![
        variable("PATH", VariableValue::Text("/opt/bin:/usr/bin".into())),
        variable("TOKEN", VariableValue::Secret("service_token".into())),
        variable("OTHER", VariableValue::Unset("other_token".into())),
    ];
    assert!(told(&reply(&input), "node").contains(
        "they are registered under [env] in config.toml for every node, or in node/config.toml for `mac` alone, whose entries win:\n  - PATH=/opt/bin:/usr/bin\n  - TOKEN: the value of secret service_token; where output holds the value as given, [redacted:service_token] replaces it\n  - OTHER: not set, because `mac` cannot open secret other_token; the owner sets it with `enco secret set other_token`"
    ));
}

#[test]
fn plugins_that_cannot_run_are_told_until_every_one_can_again() {
    let mut input = input();
    assert!(note(&reply(&input), "plugins").is_none());
    let mut round = |unavailable: Vec<UnavailablePlugin>, seq| {
        input.unavailable = unavailable;
        input
            .transcript
            .items
            .push(incoming(seq, "2026-10-02T14:00:00Z", "go on"));
        let plan = reply(&input);
        input.previous = Some(plan.clone());
        plan
    };
    assert!(told(&round(vec![cannot_run("web")], 1), "plugins").contains("\n- web: {"));
    let over = round(vec![], 2);
    assert_eq!(told(&over, "plugins"), "Every plugin can run here now.");
    // It is said once.
    assert_eq!(note(&round(vec![], 3), "plugins"), note(&over, "plugins"));
}

#[test]
fn a_backup_model_extends_its_request_whatever_the_reason_the_first_one_failed_for() {
    let mut input = input();
    owner(&mut input).memories = vec![memory("food", "Likes rice".into(), false)];
    let mut run = |refusal: Option<&str>, seq| {
        let failure = |refusal| enco_sdk::protocol::failure("provider.server", refusal, true);
        input.reply.passed_over = refusal
            .into_iter()
            .map(|refusal| PassedOver {
                endpoint: "chat".into(),
                failure: failure(refusal),
            })
            .collect();
        input
            .transcript
            .items
            .push(incoming(seq, "2026-10-02T14:00:00Z", "go on"));
        let plan = reply(&input);
        input.previous = Some(plan.clone());
        plan
    };
    // The service names each request it refuses, so no two refusals read the same.
    let first = run(Some("overloaded, request 1"), 1);
    let second = run(Some("overloaded, request 2"), 2);
    assert!(second.items.starts_with(&first.items));
    assert!(told(&second, "reply-models").contains("request 2"));

    let recovered = run(None, 3);
    assert!(recovered.items.starts_with(&second.items));
    assert_eq!(
        told(&recovered, "reply-models"),
        "You are no longer using a backup reply model."
    );
    // What the Agent recalled in the outage is still what it reads.
    assert_eq!(text(&recovered).matches("Likes rice").count(), 1);
}

#[test]
fn the_first_image_extends_the_request_of_a_model_that_cannot_view_it() {
    let mut input = input();
    input.reply.accepts.clear();
    input.transcript.items = vec![incoming(1, "2026-10-02T14:00:00Z", "start")];
    let first = reply(&input);
    assert!(text(&first).contains("You cannot view images with this reply model."));

    let mut item = incoming(2, "2026-10-02T14:01:00Z", "look");
    item.message.parts.push(Part::Image(image(12)));
    input.transcript.items.push(item);
    input.previous = Some(first.clone());
    assert!(reply(&input).items.starts_with(&first.items));
}

#[test]
fn safe_mode_tells_the_node_and_what_cannot_be_used_there_alone() {
    let mut input = input();
    input.children.push(child());
    input.unavailable.push(cannot_run("web"));
    input.reply.passed_over.push(PassedOver {
        endpoint: "chat".into(),
        failure: enco_sdk::protocol::failure("provider.auth", "no key", false),
    });
    input.safe_mode = Some(SafeMode::Owner);
    let plan = reply(&input);
    // The host gives no README then, which does not mean that the node has none.
    assert!(told(&plan, "node").contains("/enco/workspace"));
    assert!(!told(&plan, "node").contains("README"));
    assert!(note(&plan, "plugins").is_some());
    assert!(note(&plan, "reply-models").is_some());
    assert!(note(&plan, "children").is_none());
}
