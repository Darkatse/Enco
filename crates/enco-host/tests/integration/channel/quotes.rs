//! A quote is read before its input is accepted, and is recorded with who said it, what was
//! attached and which mapper call it came from.
use super::*;

#[tokio::test]
async fn fetched_quotes_record_identity_attachments_and_fetch_origin_with_the_event() {
    let dir = tempfile::tempdir().unwrap();
    let Harness {
        deps,
        kernel,
        store,
        adapter,
        updates,
        mut polling,
        mut sending,
        mut fetching,
        mut quoting,
        ..
    } = harness(dir.path(), ScriptedProvider::new(vec![reply("done")])).await;
    let channel = start(&deps, &adapter).await;
    receive(&mut polling).await;
    let content = MessageContent {
        text: "what is in this picture?".into(),
        attachments: Vec::new(),
        unviewable: Vec::new(),
        quote: Some(enco_kernel::ChannelQuote {
            kind: QuoteKind::Reply,
            messages: enco_kernel::ChannelQuoted::Fetch("replied-message".into()),
        }),
    };
    updates
        .send(vec![update(1, Action::Message(content))])
        .await
        .unwrap();
    let quote_read = receive(&mut quoting).await;
    assert_eq!(quote_read.locator, "replied-message");
    let origin = MappingOrigin {
        call: ContentHash::of(b"quoted response"),
        index: 0,
    };
    quote_read
        .result
        .send(Ok(Fetched {
            origin: Some(origin),
            content: Ok(vec![
                quoted_message(
                    "owner",
                    "Original owner name",
                    "a picture",
                    vec![Attachment {
                        name: "photo".into(),
                        locator: "quoted-image".into(),
                    }],
                ),
                quoted_message("bot", "Bot", "my earlier answer", Vec::new()),
            ]),
        }))
        .unwrap();
    let image_read = receive(&mut fetching).await;
    assert_eq!(image_read.locator, "quoted-image");
    image_read
        .result
        .send(Ok(fetched(Ok(PNG.to_vec()))))
        .unwrap();
    assert_eq!(receive(&mut polling).await, json!(1));
    receive(&mut sending).await.result.send(Ok(())).unwrap();
    channel.shutdown().await.unwrap();
    let session = kernel.open_session("main").await.unwrap();
    let events = consumed(&kernel, session.id).await;
    let event = events.into_iter().next().unwrap();
    let EventBody::UserMessage {
        quote: Some(quote), ..
    } = &event.body
    else {
        panic!("quoted input expected")
    };
    assert_eq!(quote.fetched, Some(origin));
    let Quoted::Messages(messages) = &quote.messages else {
        panic!("quoted messages expected")
    };
    assert!(messages[0].owner && !messages[0].yours);
    assert!(!messages[1].owner && messages[1].yours);
    assert_eq!(messages[0].text, "a picture");
    let enco_core::Attachment::Image(quoted_image) = &messages[0].attachments[0] else {
        panic!("expected image")
    };
    assert_eq!(store.get_blob(&quoted_image.content).await.unwrap(), PNG);
    assert!(
        event
            .canonical_message()
            .parts
            .iter()
            .any(|part| matches!(part, Part::Image(image) if image == quoted_image))
    );
    kernel.shutdown().await.unwrap();
}
