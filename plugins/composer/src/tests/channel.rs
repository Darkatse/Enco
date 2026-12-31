//! Channel context keeps its original speakers and remains quoted through composition.
use super::*;

/// The line of `note` that has `fact`.
fn line<'a>(note: &'a str, fact: &str) -> &'a str {
    note.lines().find(|line| line.contains(fact)).expect(fact)
}

/// How deep the line of `note` that has `fact` is quoted.
fn depth(note: &str, fact: &str) -> usize {
    let marks = line(note, fact).chars();
    marks.take_while(|mark| *mark == '>').count()
}

#[test]
fn group_history_quotes_prior_messages_and_preserves_recorded_owner_flags() {
    let mut input = input();
    let mut item = incoming(1, "2026-10-02T14:03:00Z", "What do you think?");
    let event = event_of(&mut item);
    event.source = member(false);
    let EventBody::UserMessage(message) = &mut event.body else {
        panic!("message fixture")
    };
    message.earlier = vec![
        EarlierMessage {
            received_at: datetime("2026-10-02T14:00:00Z"),
            sender: Some("7".into()),
            sender_name: Some("Ada".into()),
            owner: true,
            text: "Let's discuss the photo".into(),
            attachments: vec!["photo".into()],
            quote: None,
        },
        EarlierMessage {
            received_at: datetime("2026-10-02T14:01:00Z"),
            sender: Some("55".into()),
            sender_name: None,
            owner: false,
            text: "I agree".into(),
            attachments: vec![],
            quote: None,
        },
    ];
    input.transcript.items.push(item);
    let Composition::Reply(first) = Plugin::compose("{}".into(), input.clone()).unwrap() else {
        panic!("expected reply")
    };
    let note = note_on(&first, 1);
    // What the owner said there is not put down to the name they go by, which others may use too.
    let by_owner = line(note, "Let's discuss the photo");
    assert!(by_owner.contains("2026-10-02 10:00") && !by_owner.contains("Ada"));
    let by_another = line(note, "I agree");
    assert!(by_another.contains("2026-10-02 10:01") && by_another.contains("55"));
    for quoted in ["Let's discuss the photo", "attachment: photo", "I agree"] {
        assert_eq!(depth(note, quoted), 1, "{quoted}");
    }
    assert_eq!(depth(note, "Ada"), 0);
    assert!(
        matches!(first.items.last(), Some(PlanItem::Log(reference)) if reference.pos == pos(1))
    );
    input.previous = Some(first.clone());
    let mut owner_input = incoming(2, "2026-10-02T14:04:00Z", "Continue");
    event_of(&mut owner_input).source = member(true);
    input.transcript.items.push(owner_input);
    let Composition::Reply(second) = Plugin::compose("{}".into(), input.clone()).unwrap() else {
        panic!("expected reply")
    };
    assert!(second.items.starts_with(&first.items));
    // The owner's own message needs no word on who it is from.
    assert!(matches!(second.items.last(), Some(PlanItem::Log(own)) if own.note.is_none()));
}

fn quoted(depth: u8, name: Option<&str>, body: &str) -> QuotedMessage {
    QuotedMessage {
        depth,
        sender: None,
        sender_name: name.map(str::to_owned),
        owner: false,
        yours: false,
        conversation_name: None,
        sent_at: None,
        text: body.into(),
        attachments: vec![],
        unviewable: vec![],
    }
}

#[test]
fn quote_only_forward_keeps_nested_speakers_images_and_frozen_notes() {
    let mut input = input();
    let mut item = incoming(1, "2026-10-02T14:03:00Z", "");
    event_of(&mut item).source = member(true);
    let mut parent = quoted(0, Some("Ada"), "");
    parent.sent_at = Some(datetime("2026-10-01T14:00:00Z"));
    let mut child = quoted(1, Some("Bot"), "First line\nSecond line");
    child.yours = true;
    child.attachments.push(AttachmentRef::Image(image(12)));
    child.unviewable.push(Unviewable {
        what: "location".into(),
        reason: UnviewableReason::Unsupported,
    });
    let mut channel = quoted(0, None, "Cloudy tomorrow");
    channel.conversation_name = Some("Weather News".into());
    let EventBody::UserMessage(message) = &mut event_of(&mut item).body else {
        panic!("message fixture")
    };
    message.quote = Some(Quote {
        kind: QuoteKind::Forward,
        messages: Quoted::Messages(vec![parent, child, channel]),
    });
    item.message.parts = vec![Part::Image(image(12))];
    input.transcript.items.push(item);
    let first = reply(&input);
    let note = text(&first);
    for (fact, deep) in [
        ("2026-10-01 10:00", 1),
        ("First line", 2),
        ("Second line", 2),
        ("/images/12.png", 2),
        ("location", 2),
        ("Weather News: Cloudy tomorrow", 1),
    ] {
        assert_eq!(depth(&note, fact), deep, "{fact}");
    }
    assert!(line(&note, "2026-10-01 10:00").contains("Ada"));
    assert!(matches!(first.items.last(), Some(PlanItem::Log(reference)) if reference.images));
    input.previous = Some(first.clone());
    input
        .transcript
        .items
        .push(incoming(2, "2026-10-02T14:04:00Z", "Continue"));
    assert!(reply(&input).items.starts_with(&first.items));
    input.reply.accepts.clear();
    let text_only = reply(&input);
    assert!(text(&text_only).contains("/images/12.png"));
    assert_eq!(text_only.omitted.len(), 1);
    assert!(
        text_only
            .items
            .iter()
            .all(|item| !matches!(item, PlanItem::Log(reference) if reference.images))
    );
}

#[test]
fn reply_quotes_precede_own_attachments_and_unavailable_quotes_remain_visible() {
    let mut input = input();
    let mut item = incoming(1, "2026-10-02T14:03:00Z", "What is here?");
    event_of(&mut item).source = member(false);
    let mut original = quoted(0, Some("Ada"), "Look at this");
    original.owner = true;
    original.conversation_name = Some("Rust News".into());
    original.attachments = vec![
        AttachmentRef::File(FileRef {
            name: "report.pdf".into(),
            size: 100,
            content: "report".into(),
            path: "/files/report".into(),
        }),
        AttachmentRef::Image(image(12)),
    ];
    let EventBody::UserMessage(message) = &mut event_of(&mut item).body else {
        panic!("message fixture")
    };
    message.quote = Some(Quote {
        kind: QuoteKind::Reply,
        messages: Quoted::Messages(vec![original]),
    });
    message.attachments = vec![
        AttachmentRef::Image(image(24)),
        AttachmentRef::File(FileRef {
            name: "voice message".into(),
            size: 200,
            content: "voice".into(),
            path: "/files/voice".into(),
        }),
    ];
    message.unviewable.push(Unviewable {
        what: "location".into(),
        reason: UnviewableReason::Unsupported,
    });
    item.message
        .parts
        .extend([Part::Image(image(12)), Part::Image(image(24))]);
    input.transcript.items.push(item);
    let rendered = text(&reply(&input));
    for (fact, deep) in [
        ("Look at this", 1),
        ("/files/report", 1),
        ("/images/12.png", 1),
        ("/images/24.png", 0),
        ("/files/voice", 0),
        ("location", 0),
    ] {
        assert_eq!(depth(&rendered, fact), deep, "{fact}");
    }
    assert!(line(&rendered, "Look at this").contains("Rust News"));
    assert!(rendered.find("/images/12.png").unwrap() < rendered.find("/images/24.png").unwrap());
    let EventBody::UserMessage(message) = &mut event_of(&mut input.transcript.items[0]).body else {
        panic!("message fixture")
    };
    message.quote.as_mut().unwrap().messages =
        Quoted::Unavailable("the message was deleted.".into());
    input.transcript.items[0].message.parts =
        vec![Part::Text("What is here?".into()), Part::Image(image(24))];
    assert!(text(&reply(&input)).contains("the message was deleted."));
}

#[test]
fn earlier_replies_only_name_the_target_and_forwards_keep_carried_content() {
    let mut input = input();
    let mut item = incoming(1, "2026-10-02T14:03:00Z", "Continue");
    event_of(&mut item).source = member(true);
    let target = EarlierQuotedMessage {
        depth: 0,
        sender: None,
        sender_name: Some("Bob".into()),
        owner: false,
        yours: false,
        conversation_name: None,
        sent_at: None,
        text: "Original body".into(),
        attachments: vec!["photo".into()],
        unviewable: vec![],
    };
    let earlier = |kind, messages| EarlierMessage {
        received_at: datetime("2026-10-02T14:00:00Z"),
        sender: Some("7".into()),
        sender_name: Some("Ada".into()),
        owner: false,
        text: if kind == QuoteKind::Reply {
            "I agree".into()
        } else {
            String::new()
        },
        attachments: vec![],
        quote: Some(EarlierQuote { kind, messages }),
    };
    let EventBody::UserMessage(message) = &mut event_of(&mut item).body else {
        panic!("message fixture")
    };
    message.earlier = vec![
        earlier(
            QuoteKind::Reply,
            Some(EarlierQuoted::Messages(vec![target.clone()])),
        ),
        earlier(
            QuoteKind::Forward,
            Some(EarlierQuoted::Messages(vec![target])),
        ),
        earlier(QuoteKind::Reply, None),
    ];
    input.transcript.items.push(item);
    let rendered = text(&reply(&input));
    let answer = line(&rendered, "I agree");
    assert!(answer.contains("Ada") && answer.contains("Bob"), "{answer}");
    // The other answers a message that is not there any more, and is still told.
    assert_eq!(rendered.matches("I agree").count(), 2);
    assert_eq!(rendered.matches("Original body").count(), 1);
    assert_eq!(depth(&rendered, "Bob: Original body"), 2);
    assert_eq!(depth(&rendered, "attachment: photo"), 2);
}
