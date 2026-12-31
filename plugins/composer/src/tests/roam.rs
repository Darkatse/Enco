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

/// The Session went from `vps` to `mac`.
fn went() -> TranscriptFact {
    TranscriptFact::HolderChanged(HolderChange::Roam(Some(Roam {
        from: "vps".into(),
        to: "mac".into(),
        by: Some("main".into()),
    })))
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
        note_on(&reply(&input), 9).to_owned()
    };
    let interrupted = told(vec![]);
    assert_eq!(told(vec![went()]), interrupted);
    let taken_over = TranscriptFact::HolderChanged(HolderChange::Takeover(None));
    assert_ne!(told(vec![taken_over]), interrupted);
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
    input.transcript.items.push(recorded(5, went()));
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
    let [
        PlanItem::Log(went),
        PlanItem::Message(node),
        PlanItem::Message(others),
        PlanItem::Log(arrived),
    ] = &after.items[before.items.len()..]
    else {
        panic!("{:?}", after.items)
    };
    assert_eq!((went.pos, arrived.pos), (pos(5), pos(6)));
    assert!(went.note.is_some());
    assert_eq!(node.sources[0].id, "node");
    assert!(node.text.contains("`mac`"), "{}", node.text);
    assert_eq!(others.sources[0].id, "other-nodes");
    assert!(others.text.contains("`vps`"), "{}", others.text);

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
