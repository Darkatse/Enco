#![expect(clippy::unwrap_used, reason = "fixtures fail the test with context")]
use crate::support::channel;
use enco_core::{MappingRecord, Outgoing};
use enco_kernel::{
    CHANNEL_UNANSWERED_MAX, ChannelActivityUpdate, ChannelCallError, ChannelReading, Store,
};
use serde_json::{Value, json};
use wiremock::{Mock, MockServer, ResponseTemplate, matchers::path};

#[tokio::test]
async fn recorded_channel_calls() {
    let server = MockServer::start().await;
    let (root, store, identified) = channel::telegram_account(&server).await;
    let raw = json!({"ok": true, "result": [{"update_id": 12, "message": {
        "message_id": 7, "from": {"id": 9, "is_bot": false, "first_name": "A"},
        "chat": {"id": 9, "type": "private"}, "text": "hello"
    }}]});
    Mock::given(path("/bot42:test-secret/getUpdates"))
        .respond_with(ResponseTemplate::new(200).set_body_json(&raw))
        .mount(&server)
        .await;
    Mock::given(path("/bot42:test-secret/sendRichMessage"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"ok": true, "result": {"message_id": 88}})),
        )
        .up_to_n_times(1)
        .mount(&server)
        .await;
    let code = crate::support::registered_code(31);
    let account = identified.identity().channel_account();
    assert_eq!(account.as_str(), "telegram:42");
    let adapter = channel::connect(&*identified);
    let updates = channel::messages(adapter.clone()).await;
    assert_eq!(updates.len(), 1);
    assert_eq!(updates[0].key, "12");
    assert_eq!(updates[0].origin.index, 0);
    let record = mapping(&*store, updates[0].origin.call).await;
    assert_eq!(record.code, code);
    assert_eq!(record.export, "channel.received");
    assert_eq!(
        record.arguments["identity"],
        json!({"protocol":"telegram", "account":"42", "facts": "{\"username\":\"FixtureBot\"}"})
    );
    assert_eq!(record.arguments["state"], Value::Null);
    let response = &record.arguments["arrival"]["response"];
    let body = store
        .evidence(&serde_json::from_value(response["body"].clone()).unwrap())
        .await
        .unwrap();
    assert_eq!(serde_json::from_slice::<Value>(&body).unwrap(), raw);
    let invalid_state = channel::reading(adapter.clone(), Some(Value::Null)).await;
    assert!(
        matches!(invalid_state, Ok(enco_kernel::ChannelReading::Reset {failure, ..}) if failure.code == "channel.invalid_state")
    );
    let sent = adapter
        .send(
            "9",
            &Outgoing {
                text: "hello".into(),
                file: None,
            },
        )
        .await
        .unwrap();
    assert_eq!(sent.message.as_deref(), Some("88"));
    let record = mapping(&*store, sent.origin.call).await;
    assert_eq!(record.export, "channel.answered");
    assert_eq!(record.code, code);
    Mock::given(path("/bot42:test-secret/sendRichMessage"))
        .respond_with(ResponseTemplate::new(200).set_body_string("protocol drift"))
        .with_priority(1)
        .mount(&server)
        .await;
    let error = adapter
        .send(
            "9",
            &Outgoing {
                text: "again".into(),
                file: None,
            },
        )
        .await;
    assert!(
        matches!(error, Err(ChannelCallError::Protocol(ref fault)) if fault.unknown && fault.origin.is_some())
    );
    for request in server.received_requests().await.unwrap() {
        assert!(request.url.path().starts_with("/bot42:test-secret/"));
    }
    // A failed evidence write is a storage failure, not a normal protocol refusal.
    rusqlite::Connection::open(root.path().join("enco.db"))
        .unwrap()
        .execute_batch("DROP TABLE evidence")
        .unwrap();
    assert!(matches!(
        channel::reading(adapter.clone(), None).await,
        Err(ChannelCallError::Store(_))
    ));
}

/// A connection is polled day and night, and shows its views again and again. What leaves nothing
/// to trace back to it is not kept; a failure is.
#[tokio::test]
async fn a_poll_without_news_and_an_answered_view_leave_no_record() {
    let server = MockServer::start().await;
    let (root, store, adapter) = channel::telegram(&server).await;
    let answer = |method: &str, status: u16, body: Value| {
        Mock::given(path(format!("/bot42:test-secret/{method}")))
            .respond_with(ResponseTemplate::new(status).set_body_json(body))
            .mount(&server)
    };
    answer("getUpdates", 200, json!({"ok": true, "result": []})).await;
    answer("deleteMessage", 200, json!({"ok": true, "result": true})).await;
    let refused = json!({"ok": false, "error_code": 400, "description": "Bad Request"});
    answer("sendChatAction", 400, refused).await;
    let recorded = async |export: &str| {
        let evidence = crate::support::evidence(root.path(), &*store).await;
        let records = evidence.iter().map(|bytes| serde_json::from_slice(bytes));
        let records = records.filter_map(Result::<MappingRecord, _>::ok);
        records.filter(|record| record.export == export).count()
    };
    let polled = async |state: Option<Value>| {
        let reading = channel::reading(adapter.clone(), state).await.unwrap();
        let ChannelReading::Batch { protocol, .. } = reading else {
            panic!("unexpected reset")
        };
        protocol
    };
    let state = polled(None).await;
    assert!(state.is_some(), "the first poll gives the state");
    assert_eq!(recorded("channel.received").await, 1);
    assert_eq!(polled(state).await, None);
    assert_eq!(recorded("channel.received").await, 1);

    let removed = adapter.activity("9", Some("7"), &ChannelActivityUpdate::Remove);
    assert_eq!(removed.await.unwrap(), None);
    assert_eq!(recorded("channel.answered").await, 0);
    let fault = channel::fault(adapter.presence("9").await);
    let record = mapping(&*store, fault.origin.unwrap().call).await;
    assert_eq!(record.export, "channel.answered");
}

async fn mapping(store: &dyn Store, hash: enco_core::ContentHash) -> MappingRecord {
    let bytes = store.evidence(&hash).await.unwrap();
    assert!(
        !bytes
            .windows(b"42:test-secret".len())
            .any(|part| part == b"42:test-secret")
    );
    serde_json::from_slice(&bytes).unwrap()
}

/// A service that gives no answer is asked again for a while. Then reading ends with the failure,
/// by which this node lets another serve the account.
#[tokio::test]
async fn reading_ends_once_the_service_has_not_answered_for_long() {
    let server = MockServer::start().await;
    let (_root, _store, adapter) = channel::telegram(&server).await;
    Mock::given(path("/bot42:test-secret/getUpdates"))
        .respond_with(ResponseTemplate::new(502))
        .mount(&server)
        .await;
    tokio::time::pause();
    let began = tokio::time::Instant::now();
    let fault = channel::fault(channel::reading(adapter, None).await);
    assert!(fault.failure.retryable && !fault.fatal);
    let lasted = began.elapsed();
    assert!(lasted >= CHANNEL_UNANSWERED_MAX, "{lasted:?}");
}

#[tokio::test]
async fn attachment_exchange_records_each_complete_mapper_input() {
    let server = MockServer::start().await;
    Mock::given(path("/gateway/bot42:test-secret/getMe"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"ok": true, "result": {"id": 42, "username": "FixtureBot"}})),
        )
        .mount(&server)
        .await;
    let (root, store, adapter) = channel::open(
        channel::TELEGRAM,
        "token",
        &format!("{}/gateway", server.uri()),
    )
    .await;
    Mock::given(path("/gateway/bot42:test-secret/getFile"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"ok": true, "result": {"file_path": "images/a.png"}})),
        )
        .mount(&server)
        .await;
    let image = include_bytes!("fixtures/pixel.png");
    Mock::given(path("/gateway/file/bot42:test-secret/images/a.png"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(image))
        .mount(&server)
        .await;
    let fetched = adapter.fetch_file("a-image").await.unwrap();
    assert_eq!(fetched.content.unwrap(), image);
    let records: Vec<MappingRecord> = crate::support::evidence(root.path(), &*store)
        .await
        .iter()
        .filter_map(|bytes| serde_json::from_slice(bytes).ok())
        .collect();
    assert_eq!(
        records
            .iter()
            .filter(|record| record.export == "channel.identified")
            .count(),
        1
    );
    let mut calls: Vec<_> = records
        .into_iter()
        .filter(|record| record.export == "channel.fetch")
        .collect();
    calls.sort_by_key(|record| record.arguments["responses"].as_array().unwrap().len());
    assert_eq!(calls.len(), 3);
    for (index, call) in calls.iter().enumerate() {
        assert_eq!(call.code, crate::support::registered_code(31));
        assert_eq!(call.arguments["locator"], "a-image");
        assert!(call.arguments["limit"].is_u64());
        let responses = call.arguments["responses"].as_array().unwrap();
        assert_eq!(responses.len(), index);
        if index == 2 {
            let body = store
                .evidence(&serde_json::from_value(responses[1]["body"].clone()).unwrap())
                .await
                .unwrap();
            assert_eq!(body, image);
        }
    }
}
