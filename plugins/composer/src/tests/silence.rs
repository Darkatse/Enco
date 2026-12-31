use super::delegation::{child_source, tool};
use super::*;

#[test]
fn only_noninteractive_inputs_offer_silence_when_the_tool_is_available() {
    let mut owner = incoming(1, "2026-10-02T14:03:00Z", "hello");
    let message = event_of(&mut owner).body.clone();
    let session_message = EventBody::SessionMessage(SessionMessage {
        text: "Evidence".into(),
        file: None,
    });
    // Whether each input is interactive, as the kernel decides it.
    let cases = [
        (EventSource::Cli, message.clone(), true),
        (member(false), message, true),
        (EventSource::Cli, EventBody::Backtrack(Some(pos(1))), true),
        (EventSource::Parent, session_message.clone(), true),
        (
            EventSource::Scheduler,
            EventBody::Reminder(Reminder {
                schedule: "schedule".into(),
                due_at: datetime("2026-10-02T14:03:00Z"),
                skipped: 0,
                text: "routine check".into(),
            }),
            false,
        ),
        (
            EventSource::Registry,
            EventBody::PluginRolledBack(Rollback {
                plugin: "fixture".into(),
                failed: PluginCode::Registration(2),
                replacement: Some(PluginCode::Registration(1)),
                failure: enco_sdk::protocol::failure("plugin.trap", "probe trapped", false),
                text: "rolled back".into(),
            }),
            false,
        ),
        (child_source(), session_message, false),
        (
            child_source(),
            EventBody::ChildRunEnded(RunEnd::Interrupted),
            false,
        ),
        (
            EventSource::Enco,
            EventBody::Contact(ContactNotice {
                node: Some("vps".into()),
                change: ContactChange::Back,
            }),
            false,
        ),
        (
            EventSource::Enco,
            EventBody::BackgroundCommandEnded(BackgroundCommandEnded {
                command: "make".into(),
                node: None,
                started_at: datetime("2026-10-02T14:00:00Z"),
                end: BackgroundCommandEnd::Exited(Some(0)),
                output_file: "make.out".into(),
                output: "built".into(),
            }),
            false,
        ),
    ];
    for available in [false, true] {
        for (source, body, interactive) in &cases {
            let mut input = input();
            input.session.parent = Some(SessionSource {
                id: "parent".into(),
                name: "root".into(),
            });
            if available {
                input.tools.push(tool("reply_skip"));
            }
            let mut item = incoming(2, "2026-10-02T14:05:00Z", "input");
            let event = event_of(&mut item);
            event.source = source.clone();
            event.body = body.clone();
            event.interactive = *interactive;
            item.message.parts = match body {
                EventBody::Reminder(reminder) => vec![Part::Text(reminder.text.clone())],
                EventBody::PluginRolledBack(rollback) => {
                    vec![Part::Text(rollback.text.clone())]
                }
                EventBody::UserMessage(message) => vec![Part::Text(message.text.clone())],
                EventBody::SessionMessage(message) => vec![Part::Text(message.text.clone())],
                EventBody::BackgroundCommandEnded(ended) => vec![Part::Text(ended.output.clone())],
                EventBody::Backtrack(_)
                | EventBody::ChildRunEnded(_)
                | EventBody::Fork(_)
                | EventBody::WorkCutOff(_)
                | EventBody::Contact(_)
                | EventBody::Halt(_) => vec![],
            };
            input.transcript.items = vec![owner.clone(), item];
            let plan = reply(&input);
            assert_eq!(plan.tools.iter().any(|id| id == "reply_skip"), available);
            let note = &written(&plan).next_back().unwrap().text;
            assert_eq!(note.contains("reply_skip"), available && !interactive);
        }
    }
}

/// Work that was cut off is there to go on with, so nothing says that the turn may just end.
#[test]
fn work_that_was_cut_off_does_not_offer_silence() {
    let mut input = input();
    input.tools.push(tool("reply_skip"));
    let mut item = incoming(1, "2026-10-02T14:05:00Z", "");
    let event = event_of(&mut item);
    event.source = EventSource::Enco;
    event.body = EventBody::WorkCutOff(Some("mac".into()));
    event.interactive = false;
    item.message.parts.clear();
    input.transcript.items = vec![item];
    assert!(!note_on(&reply(&input), 1).contains("reply_skip"));
}
