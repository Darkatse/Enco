//! A Session that went on at another node reads where it was and where it is, and its request goes
//! on from the one before.
use super::delegation::{call, tool};
use super::*;
use enco_sdk::types::Usage;

/// The entry at `seq` that records `fact`.
pub(super) fn recorded(seq: u64, fact: TranscriptFact) -> TranscriptItem {
    TranscriptItem {
        pos: pos(seq),
        fact,
        message: Message {
            role: Role::User,
            parts: vec![],
        },
    }
}

fn went(by: Option<&str>) -> TranscriptFact {
    TranscriptFact::HolderChanged(HolderChange::Roam(Some(Roam {
        from: "vps".into(),
        to: "mac".into(),
        by: by.map(Into::into),
    })))
}

/// `vps` took the Session over from `mac`, which was `removed` from the Space or not: the owner had
/// it do so, or `mac` was away since `absent_since`.
fn taken_over(removed: bool, absent_since: Option<&str>) -> TranscriptFact {
    TranscriptFact::HolderChanged(HolderChange::Takeover(Some(Takeover {
        from: "mac".into(),
        removed,
        to: "vps".into(),
        absent_since: absent_since.map(datetime),
    })))
}

/// The note on `fact` in the history of the Session `name`.
fn note(name: &str, fact: TranscriptFact) -> String {
    let mut input = input();
    input.session.name = name.into();
    input.transcript.items = vec![recorded(1, fact)];
    note_on(&reply(&input), 1).to_owned()
}

#[test]
fn the_note_on_a_change_of_node_says_who_decided_and_where_the_history_happened() {
    let where_it_is = "Up to here you were on `vps`; from here on you are on `mac`.";
    assert_eq!(note("main", went(Some("main"))), where_it_is);
    assert_eq!(
        note("main", went(None)),
        format!("The owner asked you to continue on `mac`. {where_it_is}")
    );
    for by in [Some("main"), None] {
        assert_eq!(
            note("main/research", went(by)),
            format!("`main` went to `mac`, and you went with it. {where_it_is}")
        );
    }
    let unnamed = note(
        "main",
        TranscriptFact::HolderChanged(HolderChange::Roam(None)),
    );
    assert!(!unnamed.contains('`'), "{unnamed}");
}

/// Work that a takeover cut off here may have been finished where it was done. What the next input is
/// told does not call the history above all of it, as it does of work that was only interrupted.
#[test]
fn work_that_was_taken_over_is_known_only_as_far_as_it_arrived() {
    let told = |facts: Vec<TranscriptFact>| {
        let mut input = input();
        input.transcript.run_ends = vec![RunEnded {
            pos: pos(1),
            end: RunEnd::Interrupted,
        }];
        let facts = (2..).zip(facts).map(|(seq, fact)| recorded(seq, fact));
        input.transcript.items = facts.collect();
        input
            .transcript
            .items
            .push(incoming(9, "2026-10-02T14:00:00Z", "How far is it?"));
        text(&reply(&input))
    };
    let all_of_it = "The tool results above show what you did";
    assert!(told(vec![]).contains(all_of_it));
    assert!(told(vec![went(None)]).contains(all_of_it));
    let taken_over = told(vec![taken_over(false, None)]);
    assert!(!taken_over.contains(all_of_it), "{taken_over}");
    assert!(taken_over.contains("may have gone on elsewhere after the tool results above"));
}

/// The note on a takeover says where the history may lack something, and whether that comes yet.
#[test]
fn the_note_on_a_takeover_says_what_may_be_missing_and_whether_it_comes() {
    assert_eq!(
        note("main", taken_over(false, None)),
        "`mac` could not be reached, so the owner had you carry on here, on `vps`, from the last thing that had arrived. You may have done more on `mac` after this point, so what looks unfinished here may be finished there; if it comes back, you will be told what. Files that are only on `mac` are out of reach until then."
    );
    let since = Some("2026-10-02T14:32:10-04:00");
    assert_eq!(
        note("main", taken_over(false, since)),
        "`mac` lost contact with your Space at 2026-10-02 14:32, so you carry on here, on `vps`, from the last thing that had arrived. You may have done more on `mac` after this point, so what looks unfinished here may be finished there; if it comes back, you will be told what. Files that are only on `mac` are out of reach until then."
    );
    let gone = "You may have done more on `mac` after this point; what that was will not arrive, and neither will files that are only there.";
    assert_eq!(
        note("main", taken_over(true, None)),
        format!(
            "`mac` is no longer in your Space, so the owner had you carry on here, on `vps`, from the last thing that had arrived. {gone}"
        )
    );
    assert_eq!(
        note("main", taken_over(true, since)),
        format!(
            "`mac` is no longer in your Space, so you carry on here, on `vps`, from the last thing that had arrived. {gone}"
        )
    );
    assert_eq!(
        note("main/research", taken_over(false, None)),
        "`mac` could not be reached, so the owner had `main` carry on here, on `vps`, and you with it, from the last thing that had arrived. You may have done more on `mac` after this point, so what looks unfinished here may be finished there; if it comes back, `main` will be told what. Files that are only on `mac` are out of reach until then."
    );
    assert_eq!(
        note("main/research", taken_over(false, since)),
        "`mac` lost contact with your Space at 2026-10-02 14:32, so `main` carries on here, on `vps`, and you with it, from the last thing that had arrived. You may have done more on `mac` after this point, so what looks unfinished here may be finished there; if it comes back, `main` will be told what. Files that are only on `mac` are out of reach until then."
    );
    let unnamed = TranscriptFact::HolderChanged(HolderChange::Takeover(None));
    let unnamed = note("main", unnamed);
    assert!(!unnamed.contains('`') && unnamed.contains("You may have done more there"));
}

/// What had been done elsewhere is told as the Session's own work, whose effects may be in place.
#[test]
fn the_rest_of_the_work_done_elsewhere_is_introduced_as_its_own() {
    let told = |node: Option<&str>, by_children| {
        let mut input = input();
        let mut item = incoming(1, "2026-10-02T14:00:00Z", "You ran `make`: ok");
        let event = event_of(&mut item);
        event.source = EventSource::FormerHolder(node.map(Into::into));
        event.body = EventBody::Fork(ForkNotice {
            text: "You ran `make`: ok".into(),
            by_children,
        });
        event.interactive = false;
        input.transcript.items = vec![item];
        text(&reply(&input))
    };
    let alone = told(Some("mac"), false);
    assert!(
        alone.contains("The next message is the rest of what you did on `mac`, which had not arrived when you went on elsewhere. It is your own work, missing from the history above. Its effects may already be in place, so check before doing any of it again."),
        "{alone}"
    );
    let with_children = told(Some("mac"), true);
    assert!(with_children.contains("the rest of what you and your child Sessions did on `mac`"));
    assert!(with_children.contains("It is your own work and theirs,"));
    // It hears that the node is back for good only later, and would take it to be away till then.
    assert!(alone.contains("`mac` was back in contact when it sent this"));
    assert!(told(None, false).contains("on the machine you were on before"));
}

#[test]
fn the_note_on_a_node_that_was_not_reached_says_why_and_where_the_session_still_is() {
    let stayed = |by: Option<&str>, failure| {
        let failed = RoamFailed {
            from: "vps".into(),
            to: "mac".into(),
            by: by.map(Into::into),
            failure,
        };
        note("main", TranscriptFact::RoamFailed(failed))
    };
    assert_eq!(
        stayed(Some("main"), RoamFailure::NotConnected),
        "You did not get to `mac`: it was not connected with `vps`. You are still on `vps`."
    );
    let unusable = |session: &str| {
        RoamFailure::NoReplyModel(UnusableProfile {
            session: session.into(),
            profile: "default".into(),
        })
    };
    let models = "none of the reply models of profile `default` is available there now.";
    assert_eq!(
        stayed(None, unusable("main")),
        format!(
            "The owner asked you to continue on `mac`, but you did not get there: {models} You are still on `vps`."
        )
    );
    assert!(
        stayed(Some("main"), unusable("main/research")).contains(&format!(
            "your child Session `research` could not work there: {models}"
        ))
    );
}

/// Going to another node leaves the request as it was and adds to its end: that the Session went,
/// then the node it is on now, then what came in. What the service measured before still counts,
/// for the tools are the same by name.
#[test]
fn the_request_goes_on_from_the_one_before_on_another_node() {
    let mut input = input();
    owner(&mut input).node = node("vps");
    owner(&mut input).other_nodes = vec![other("mac", Uptime::OftenOffline)];
    input.tools = vec![tool("shell")];
    input
        .transcript
        .items
        .push(incoming(1, "2026-10-02T14:00:00Z", "Go on"));
    input.transcript.items.extend(call(2));
    input.transcript.round_ends.push(pos(4));
    let before = reply(&input);

    owner(&mut input).node = node("mac");
    owner(&mut input).other_nodes = vec![other("vps", Uptime::AlwaysOn)];
    input.transcript.items.push(recorded(5, went(Some("main"))));
    input
        .transcript
        .items
        .push(incoming(6, "2026-10-02T14:10:00Z", "And then"));
    input.previous = Some(before.clone());
    // Past the threshold only as the service counted it.
    input.reply.previous_usage = Some(Usage {
        input_tokens: 1_000,
        output_tokens: 10,
        cached_input_tokens: None,
    });
    let after = reply(&input);
    assert!(after.items.starts_with(&before.items));
    let added: Vec<_> = after.items[before.items.len()..]
        .iter()
        .map(|item| match item {
            PlanItem::Message(inline) => Some(inline),
            PlanItem::Log(reference) => reference.note.as_ref(),
        })
        .map(|note| note.and_then(|note| note.text.lines().next()))
        .collect();
    let [Some(went), Some(node), Some(others), None] = added[..] else {
        panic!("{added:?}")
    };
    assert!(went.ends_with("from here on you are on `mac`."), "{went}");
    assert!(node.starts_with("You are on node `mac`"), "{node}");
    assert!(
        others.starts_with("Other nodes in your Space: `vps`."),
        "{others}"
    );

    input.reply.previous_usage = Some(Usage {
        input_tokens: 90_000,
        output_tokens: 10,
        cached_input_tokens: None,
    });
    assert!(matches!(
        Plugin::compose("{}".into(), input).unwrap(),
        Composition::Compact(_)
    ));
}

/// The other nodes are named again only when they changed, one that its owner says is often offline
/// with that. Once the Session can go to none, that is
/// said, whether the Space has none left or the Session may not go.
#[test]
fn the_other_nodes_are_told_when_they_change() {
    let mut input = input();
    input
        .transcript
        .items
        .push(incoming(1, "2026-10-02T14:00:00Z", "Hello"));
    let told = |input: &mut ComposeInput, others: &[OtherNode]| {
        owner(input).other_nodes = others.to_vec();
        let plan = reply(input);
        let seen = input.previous.as_ref().map_or(0, |plan| plan.items.len());
        let added = Plan {
            items: plan.items[seen..].to_vec(),
            ..plan.clone()
        };
        input.previous = Some(plan);
        text(&added)
    };
    assert!(!told(&mut input, &[]).contains("node now"));
    let vps = other("vps", Uptime::AlwaysOn);
    let always_on = [vps.clone(), other("mac", Uptime::AlwaysOn)];
    let named = "Other nodes in your Space: `vps`, `mac`.";
    assert!(told(&mut input, &always_on).contains(named));
    assert_eq!(told(&mut input, &always_on), "");
    let named = "Other nodes in your Space: `vps`, `mac` (often offline).";
    let often_offline = [vps, other("mac", Uptime::OftenOffline)];
    assert!(told(&mut input, &often_offline).contains(named));
    assert_eq!(
        told(&mut input, &[]),
        "Your Space has no other node you can work on now."
    );
}
