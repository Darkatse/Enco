use super::*;
use crate::test_support::*;

#[test]
fn clearing_discards_the_view_but_can_return_to_the_previous_reply() {
    let run = RunId::new();
    let attempt = AttemptId::new();
    let mut history = entries(vec![
        message(),
        EntryBody::RunStarted { run },
        started(attempt, AttemptPurpose::Reply, "reply-model"),
        completed(attempt, 120),
        round_end(),
        EntryBody::RunEnded {
            run,
            end: RunEnd::Completed,
        },
        consumed(EventBody::Backtrack { to: None }),
    ]);
    let cleared = conversation(&history);
    assert_eq!(
        cleared.iter().map(|entry| entry.pos).collect::<Vec<_>>(),
        vec![history[6].pos]
    );
    assert!(project(&cleared).items[0].message.parts.is_empty());
    assert!(!backtracked_to_input(&history));
    assert!(!has_compactable_round(&cleared));

    let mut restore = entries(vec![consumed(EventBody::Backtrack {
        to: Some(history[3].pos),
    })]);
    restore[0].pos.seq = Seq(8);
    history.extend(restore);
    let restored = conversation(&history);
    assert_eq!(
        restored
            .iter()
            .map(|entry| entry.pos.seq.0)
            .collect::<Vec<_>>(),
        vec![1, 2, 3, 4, 5, 6, 8]
    );
    assert!(has_compactable_round(&restored));
    assert!(!backtracked_to_input(&history));

    let mut retry = entries(vec![consumed(EventBody::Backtrack {
        to: Some(history[0].pos),
    })]);
    retry[0].pos.seq = Seq(9);
    history.extend(retry);
    assert!(backtracked_to_input(&history));
    assert_eq!(conversation(&history).len(), 2);
}

/// A backtrack to the last Round of a Run keeps how the Run ended, whatever was recorded in
/// between; one to an earlier Round keeps nothing after that Round.
#[test]
fn a_backtrack_to_the_last_round_of_a_run_keeps_how_the_run_ended() {
    let (here, there) = (node_ref("here"), node_ref("there"));
    let profile = "default".parse().unwrap();
    for between in [
        vec![],
        vec![consumed(EventBody::SetProfile { profile })],
        vec![
            consumed(EventBody::Roam { to: there.clone() }),
            roam_started(&there),
            roam_failed(&here, &there),
        ],
        vec![roam_started(&there), holder_changed(&here, &there)],
    ] {
        let mut h = History::default();
        let run = h.run();
        h.input(said("work"));
        let round = h.round(run);
        h.reply();
        let first = h.end_round(round, RoundEnd::ToolsSettled);
        for entry in &between {
            h.push(entry.clone());
        }
        let round = h.round(run);
        h.reply();
        let last = h.end_round(round, RoundEnd::ToolsSettled);
        for entry in &between {
            h.push(entry.clone());
        }
        h.end_run(run, RunEnd::Halted);
        let run_end = h.0.last().unwrap().pos;
        h.answered("more");
        for (target, kept) in [(first, first), (last, run_end)] {
            let mut log = h.0.clone();
            let back = consumed(EventBody::Backtrack { to: Some(target) });
            log.push(Entry {
                pos: LogPos {
                    epoch: Epoch(1),
                    seq: Seq(log.len() as u64 + 1),
                },
                at: Utc::now(),
                body: back,
            });
            let conversation = conversation(&log);
            let [.., before, _] = &conversation[..] else {
                panic!("nothing is kept")
            };
            assert_eq!(before.pos, kept, "{between:?}");
        }
    }
}

#[test]
fn commands_that_leave_the_inputs_leave_a_backtracked_reply_owed() {
    let first = LogPos {
        epoch: Epoch(1),
        seq: Seq(1),
    };
    let working_dir = WorkingDir::new(NodeId::new(), "/elsewhere".into()).unwrap();
    let steps = [
        consumed(EventBody::Backtrack { to: Some(first) }),
        consumed(EventBody::SetWorkingDir { working_dir }),
        consumed(EventBody::Compact),
        roam_started(&node_ref("there")),
        holder_changed(&node_ref("here"), &node_ref("there")),
    ];
    let mut bodies = vec![message()];
    for step in steps {
        bodies.push(step);
        assert!(backtracked_to_input(&entries(bodies.clone())));
    }
    let mut halted = bodies.clone();
    halted.push(consumed(halt()));
    assert!(!backtracked_to_input(&entries(halted)));
    bodies.push(EntryBody::RunStarted { run: RunId::new() });
    assert!(!backtracked_to_input(&entries(bodies)));
}

#[test]
fn compaction_requests_are_derived_at_pending_round_and_compaction_boundaries() {
    let mut history = entries(vec![message(), round_end(), consumed(EventBody::Compact)]);
    assert!(compaction_requested(&conversation(&history), &[]));
    assert_eq!(project(&conversation(&history)).items.len(), 1);
    assert!(has_compactable_round(&conversation(&history)));

    // A halt leaves the request in place, before and after it is consumed.
    let inputs = [event(EventBody::Compact), event(halt())];
    assert!(compaction_requested(&conversation(&history), &inputs));
    let mut halted = history.clone();
    let mut consumed_halt = entries(vec![consumed(halt())]);
    consumed_halt[0].pos.seq = Seq(4);
    halted.extend(consumed_halt);
    assert!(compaction_requested(&conversation(&halted), &[]));
    let inputs = [event(halt()), event(EventBody::Compact)];
    assert!(compaction_requested(&conversation(&history), &inputs));
    let inputs = [event(EventBody::Backtrack { to: None })];
    assert!(!compaction_requested(&conversation(&history), &inputs));

    let mut next = entries(vec![round_end()]);
    next[0].pos.seq = Seq(4);
    history.extend(next);
    assert!(!compaction_requested(&conversation(&history), &[]));
    assert!(compaction_requested(
        &conversation(&history),
        &[event(EventBody::Compact)]
    ));

    let mut next = entries(vec![
        consumed(EventBody::Compact),
        compacted(history[3].pos),
    ]);
    next[0].pos.seq = Seq(5);
    next[1].pos.seq = Seq(6);
    history.extend(next);
    assert!(!compaction_requested(&conversation(&history), &[]));
    assert!(!has_compactable_round(&conversation(&history)));
}

#[test]
fn clear_leaves_compaction_requests_on_the_departed_branch() {
    let history = entries(vec![
        message(),
        round_end(),
        consumed(EventBody::Compact),
        consumed(EventBody::Backtrack { to: None }),
    ]);
    assert!(!compaction_requested(&conversation(&history), &[]));
    assert!(!has_compactable_round(&conversation(&history)));
}
