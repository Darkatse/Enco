//! Checks the projection of recorded inputs into the guest's records.
use super::wire;
use enco_core::*;
use enco_kernel::{TranscriptFact, TranscriptItem};
use std::collections::{BTreeMap, HashMap};

fn quoted<A>(attachments: Vec<A>, depth: u8) -> QuotedMessage<A> {
    QuotedMessage {
        depth,
        sender: Some("42".into()),
        sender_name: Some("Ada".into()),
        owner: false,
        yours: false,
        conversation_name: None,
        sent_at: None,
        text: "Look here".into(),
        attachments,
        unviewable: vec![],
    }
}

fn image(size: u8) -> Image {
    Image {
        format: ImageFormat::Png,
        size: u64::from(size),
        content: ContentHash::of(&[size]),
    }
}

fn file(size: u8) -> File {
    File {
        name: format!("report-{size}.pdf"),
        size: u64::from(size),
        content: ContentHash::of(&[size]),
    }
}

fn event(body: EventBody) -> Event {
    Event {
        id: EventId::new(),
        session: SessionId::new(),
        received_at: "2026-10-29T12:00:00Z".parse().unwrap(),
        source: EventSource::Cli,
        body,
    }
}

fn transcript_item(event: Event) -> TranscriptItem {
    TranscriptItem {
        pos: LogPos {
            epoch: Epoch(1),
            seq: Seq(1),
        },
        message: event.canonical_message(),
        fact: TranscriptFact::Input(Box::new(event)),
    }
}

/// The input that `item` gives a composer, with the files it names at `paths`.
fn projected(
    item: &TranscriptItem,
    paths: &HashMap<ContentHash, String>,
    factory: &BTreeMap<PluginId, ContentHash>,
) -> Result<wire::EventBody, Failure> {
    let item = super::item(item, paths, factory, true)?;
    let Some(wire::TranscriptFact::Input(event)) = item.map(|item| item.fact) else {
        panic!("not an input")
    };
    Ok(event.body)
}

#[test]
fn recorded_attachments_keep_their_order_and_locations_in_inputs_and_quotes() {
    let event = event(EventBody::UserMessage {
        text: "Describe these".into(),
        attachments: vec![Attachment::Image(image(4)), Attachment::File(file(5))],
        unviewable: vec![],
        earlier: vec![EarlierMessage {
            received_at: "2026-10-29T11:00:00Z".parse().unwrap(),
            sender: None,
            sender_name: None,
            owner: false,
            text: "Earlier".into(),
            attachments: vec![],
            origin: MappingOrigin {
                call: ContentHash::of(b"earlier"),
                index: 0,
            },
            quote: Some(EarlierQuote {
                kind: QuoteKind::Reply,
                messages: Some(Quoted::Messages(vec![quoted(
                    vec!["voice message".into()],
                    0,
                )])),
            }),
        }],
        quote: Some(Quote {
            kind: QuoteKind::Forward,
            messages: Quoted::Messages(vec![
                quoted(
                    vec![Attachment::File(file(1)), Attachment::Image(image(2))],
                    0,
                ),
                quoted(
                    vec![Attachment::Image(image(3)), Attachment::File(file(6))],
                    1,
                ),
            ]),
            fetched: None,
        }),
    });
    let paths = (1..=6)
        .map(|size| (ContentHash::of(&[size]), format!("/blobs/{size}")))
        .collect();
    let body = projected(&transcript_item(event), &paths, &BTreeMap::new()).unwrap();
    let wire::EventBody::UserMessage(message) = body else {
        panic!("user input")
    };
    assert_eq!(
        attachment_paths(&message.attachments),
        ["/blobs/4", "/blobs/5"]
    );
    let wire::AttachmentRef::File(file) = &message.attachments[1] else {
        panic!("file attachment")
    };
    assert_eq!((file.name.as_str(), file.size), ("report-5.pdf", 5));
    assert_eq!(file.content, ContentHash::of(&[5]).to_string());
    let wire::Quoted::Messages(messages) = message.quote.unwrap().messages else {
        panic!("quoted messages")
    };
    assert_eq!(
        attachment_paths(&messages[0].attachments),
        ["/blobs/1", "/blobs/2"]
    );
    assert_eq!(
        attachment_paths(&messages[1].attachments),
        ["/blobs/3", "/blobs/6"]
    );
    let wire::EarlierQuoted::Messages(messages) = message.earlier[0]
        .quote
        .as_ref()
        .unwrap()
        .messages
        .as_ref()
        .unwrap()
    else {
        panic!("earlier quoted messages")
    };
    assert_eq!(messages[0].attachments, ["voice message"]);
}

fn attachment_paths(attachments: &[wire::AttachmentRef]) -> Vec<&str> {
    attachments
        .iter()
        .map(|attachment| match attachment {
            wire::AttachmentRef::Image(image) => image.path.as_str(),
            wire::AttachmentRef::File(file) => file.path.as_str(),
        })
        .collect()
}

#[test]
fn session_files_use_the_same_content_addressed_paths() {
    let item = transcript_item(event(EventBody::SessionMessage(Outgoing {
        text: "Done".into(),
        file: Some(file(7)),
    })));
    let paths = [(ContentHash::of(&[7]), "/blobs/7".to_owned())].into();
    let body = projected(&item, &paths, &BTreeMap::new()).unwrap();
    let wire::EventBody::SessionMessage(message) = body else {
        panic!("Session message")
    };
    assert_eq!(message.file.unwrap().path, "/blobs/7");
    assert!(projected(&item, &HashMap::new(), &BTreeMap::new()).is_err());
}

#[test]
fn a_rollback_says_which_host_shipped_the_factory_code_on_each_side() {
    let plugin = PluginId::new();
    let (earlier, here) = (
        ContentHash::of(b"earlier host"),
        ContentHash::of(b"this host"),
    );
    let item = transcript_item(event(EventBody::PluginRolledBack {
        rollback: RolledBack {
            plugin: "composer".parse().unwrap(),
            from: GenerationCode {
                id: GenerationId {
                    registration: RegistrationId(7),
                    plugin,
                },
                factory: Some(here),
            },
            to: Some(PluginCode::Generation {
                registration: RegistrationId(7),
                factory: Some(earlier),
            }),
            failure: Failure {
                code: code::PLUGIN_TRAP.into(),
                message: "trapped".into(),
                retryable: false,
            },
        },
        text: "rolled back".into(),
    }));
    let body = projected(&item, &HashMap::new(), &[(plugin, here)].into()).unwrap();
    let wire::EventBody::PluginRolledBack(rollback) = body else {
        panic!("rollback")
    };
    let factory = |code: &wire::PluginCode| match code {
        wire::PluginCode::Factory(factory) => (factory.settings, factory.this_host),
        wire::PluginCode::Registration(_) => panic!("factory code"),
    };
    assert_eq!(factory(&rollback.failed), (Some(7), true));
    assert_eq!(factory(&rollback.replacement.unwrap()), (Some(7), false));
}

/// Node names are the owner's, so only a Session with their context reads them; any other still
/// learns that it is on another machine.
#[test]
fn a_session_without_the_owners_context_is_told_no_node_by_name() {
    let [from, to]: [NodeName; 2] = ["vps", "mac"].map(|name| name.parse().unwrap());
    let changed = TranscriptFact::HolderChanged {
        from: from.clone(),
        to: to.clone(),
        cause: ArrivalCause::Roam { by: None },
    };
    let failed = TranscriptFact::RoamFailed {
        from,
        to: to.clone(),
        by: None,
        failure: RoamFailure::CopyIncomplete,
    };
    let node = NodeRef {
        id: NodeId::new(),
        name: to,
    };
    let introduced = TranscriptFact::NodeIntroduced(Box::new(Introduction {
        working_dir: WorkingDir::new(node.id, "/enco/workspace".into()).unwrap(),
        home: Home::new("/enco".into()).unwrap(),
        description: NodeDescription {
            node,
            machine: Machine {
                system: "macOS".into(),
                architecture: "arm64".into(),
                cores: 8,
                memory: None,
            },
            environment: vec![],
            readme: None,
        },
    }));
    let told = |fact: &TranscriptFact, names_nodes| {
        let item = TranscriptItem {
            fact: fact.clone(),
            ..transcript_item(event(EventBody::Compact))
        };
        let item = super::item(&item, &HashMap::new(), &BTreeMap::new(), names_nodes);
        item.unwrap().map(|item| item.fact)
    };
    let of_mac = TranscriptFact::Input(Box::new(event(EventBody::Contact(ContactNotice {
        node: NodeRef {
            id: NodeId::new(),
            name: "mac".parse().unwrap(),
        },
        change: ContactChange::Back,
    }))));
    for (names_nodes, name) in [(true, Some("mac")), (false, None)] {
        let Some(wire::TranscriptFact::Input(input)) = told(&of_mac, names_nodes) else {
            panic!("an input is told");
        };
        let wire::EventBody::Contact(notice) = input.body else {
            panic!("it is a contact notice");
        };
        assert_eq!(notice.node.as_deref(), name);
    }
    let named = |fact| matches!(fact, Some(wire::TranscriptFact::HolderChanged(wire::HolderChange::Roam(Some(roam)))) if roam.to == "mac");
    assert!(named(told(&changed, true)));
    assert!(matches!(
        told(&changed, false),
        Some(wire::TranscriptFact::HolderChanged(
            wire::HolderChange::Roam(None)
        ))
    ));
    for fact in [failed, introduced] {
        assert!(told(&fact, true).is_some());
        assert!(told(&fact, false).is_none());
    }
}
