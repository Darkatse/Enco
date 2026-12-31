use super::*;

/// The note the plan writes for a rollback from `failed` to `replacement`.
fn note(failed: PluginCode, replacement: Option<PluginCode>) -> String {
    let mut input = input();
    let mut item = incoming(2, "2026-10-02T14:05:00Z", "rolled back");
    let event = event_of(&mut item);
    event.source = EventSource::Registry;
    event.interactive = false;
    event.body = EventBody::PluginRolledBack(Rollback {
        plugin: "composer".into(),
        failed,
        replacement,
        failure: enco_sdk::protocol::failure("plugin.trap", "probe trapped", false),
        text: "rolled back".into(),
    });
    input.transcript.items = vec![item];
    let plan = reply(&input);
    written(&plan).next_back().unwrap().text.clone()
}

fn factory(settings: Option<u64>, this_host: bool) -> PluginCode {
    PluginCode::Factory(FactoryCode {
        settings,
        this_host,
    })
}

/// Editing source and registering again does not change the host's own code, so what is told then
/// differs from every rollback that the Agent can mend itself.
#[test]
fn only_a_failed_host_switch_is_told_apart() {
    let registration = note(PluginCode::Registration(7), Some(factory(Some(7), false)));
    let switched = note(factory(Some(7), true), Some(factory(Some(7), false)));
    assert_ne!(switched, registration);
    // New settings that failed on this host's factory code are the Agent's to fix.
    for replacement in [
        Some(factory(Some(7), true)),
        Some(factory(Some(7), false)),
        Some(factory(None, true)),
        Some(PluginCode::Registration(7)),
        None,
    ] {
        assert_eq!(note(factory(Some(8), true), replacement), registration);
    }
    let other_host = note(factory(Some(7), false), Some(factory(Some(7), false)));
    assert_eq!(other_host, registration);
}
