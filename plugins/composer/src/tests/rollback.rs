use super::*;

/// The note the plan writes for a rollback from `failed` to `replacement`.
fn note(failed: PluginCode, replacement: Option<PluginCode>) -> String {
    let mut input = input();
    let mut item = incoming(2, "2026-10-02T14:05:00Z", "rolled back");
    let event = item.event.as_mut().unwrap();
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
    reply(&input)
        .items
        .iter()
        .rev()
        .find_map(|item| match item {
            PlanItem::Message(message) => Some(message.text.clone()),
            PlanItem::Log(_) => None,
        })
        .unwrap()
}

fn factory(settings: Option<u64>, this_host: bool) -> PluginCode {
    PluginCode::Factory(FactoryCode {
        settings,
        this_host,
    })
}

#[test]
fn only_a_failed_host_switch_points_past_editing_source() {
    let switched = note(factory(Some(7), true), Some(factory(Some(7), false)));
    assert!(switched.contains("Ask the owner"));
    // New settings that failed on this host's factory code are the Agent's to fix.
    for replacement in [
        Some(factory(Some(7), true)),
        Some(factory(Some(7), false)),
        Some(factory(None, true)),
        Some(PluginCode::Registration(7)),
        None,
    ] {
        assert!(!note(factory(Some(8), true), replacement).contains("Ask the owner"));
    }
    let other_host = note(factory(Some(7), false), Some(factory(Some(7), false)));
    assert!(!other_host.contains("Ask the owner"));
    let registration = note(PluginCode::Registration(7), Some(factory(Some(7), false)));
    assert!(!registration.contains("Ask the owner"));
}
