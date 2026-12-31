//! What the Agent reads once a command of its that went on in the background has ended.
use super::*;

/// The note on the end of a command that was started 17 minutes before, for the Session of
/// [`input`].
fn told(end: BackgroundCommandEnd, node: Option<&str>, output: &str) -> String {
    let mut input = input();
    let mut item = incoming(1, "2026-12-31T14:19:30-05:00", output);
    if output.is_empty() {
        item.message.parts.clear();
    }
    let event = event_of(&mut item);
    event.source = EventSource::Enco;
    event.interactive = false;
    event.body = EventBody::BackgroundCommandEnded(BackgroundCommandEnded {
        command: "cargo test".into(),
        node: node.map(String::from),
        started_at: datetime("2026-12-31T14:02:00-05:00"),
        end,
        output_file: "$ENCO_HOME/.data/commands/01K.out".into(),
        output: output.into(),
    });
    input.transcript.items = vec![item];
    let note = note_on(&reply(&input), 1).to_owned();
    note.lines().last().unwrap().to_owned()
}

#[test]
fn the_end_of_a_command_says_how_it_ended_and_where_its_output_is() {
    let exited = |code| BackgroundCommandEnd::Exited(code);
    assert_eq!(
        told(exited(Some(101)), Some("mac"), "error"),
        "Your command `cargo test`, which you started at 2026-12-31 14:02 on `mac`, ended with exit code 101 after 17 minutes. Its output is in `$ENCO_HOME/.data/commands/01K.out` on `mac`. The next message is the last part of it, not something the owner wrote."
    );
    // Without the owner's context no node is named.
    assert_eq!(
        told(exited(None), None, ""),
        "Your command `cargo test`, which you started at 2026-12-31 14:02, ended after 17 minutes without an exit code: something killed it. Its output is in `$ENCO_HOME/.data/commands/01K.out`. It wrote nothing."
    );
    let stopped = told(BackgroundCommandEnd::Stopped, None, "");
    assert!(stopped.contains("was stopped after 17 minutes, as you asked."));
    // What it wrote is not known, so nothing is said of that.
    let cut_off = told(BackgroundCommandEnd::CutOff, Some("mac"), "");
    assert!(cut_off.contains("was cut off: Enco stopped on `mac` while it ran."));
    assert!(
        cut_off.ends_with("`$ENCO_HOME/.data/commands/01K.out` on `mac`."),
        "{cut_off}"
    );
}
