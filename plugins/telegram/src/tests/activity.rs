use super::*;
use enco_sdk::channel::{ActivityEpilogue, RunEnd, ToolActivity, ToolState};

fn view() -> ActivityView {
    ActivityView {
        elapsed_seconds: 3,
        tools: vec![ToolActivity {
            name: "read_file".into(),
            node: Some("mac".into()),
            argument: "[a]*.rs".into(),
            state: ToolState::Running,
        }],
    }
}

fn body(request: &super::super::channel::HttpRequest) -> Result<Value, String> {
    serde_json::from_slice(request.body.as_deref().ok_or("body")?).map_err(|e| e.to_string())
}

/// A view must leave the owner free to write, so it is a card with a stop button and never a message
/// draft, in a private chat too.
#[test]
fn a_view_is_a_silent_card_with_cancel_and_presence_is_typing_in_every_chat() -> Result<(), String>
{
    for chat in ["42", "-100"] {
        let id = format!("{chat}:7");
        let card =
            Plugin::activity(id.clone(), None, ActivityUpdate::View(view())).ok_or("card")?;
        assert_eq!(card.url, "/bot/sendRichMessage");
        let payload = body(&card)?;
        assert_eq!(payload["chat_id"], chat);
        assert_eq!(payload["message_thread_id"], 7);
        assert_eq!(payload["disable_notification"], true);
        // Blocks hold text as it is: the argument's Markdown characters show as written.
        let cancel = json!({"text": "Cancel", "callback_data": "cancel"});
        assert_eq!(
            payload["rich_message"]["blocks"],
            json!([
                {"type": "paragraph", "text": [
                    {"type": "bold", "text": "Working 0:03"},
                    "\n▸ ", {"type": "bold", "text": "read_file on mac"},
                    " ", {"type": "code", "text": "[a]*.rs"},
                ]},
                {"type": "buttons", "align": "left", "buttons": [cancel]},
            ])
        );
        let typing = Plugin::presence(id).ok_or("typing")?;
        assert_eq!(typing.url, "/bot/sendChatAction");
        assert_eq!(
            body(&typing)?,
            json!({"chat_id": chat, "message_thread_id": 7, "action": "typing"})
        );
    }
    Ok(())
}

/// What runs now stands out. A file name is no link, though Telegram would take it for a site; an
/// address is one, unless the host shortened it, for then it leads elsewhere.
#[test]
fn a_card_sets_running_tools_in_bold_and_links_only_whole_addresses() -> Result<(), String> {
    let tool = |name: &str, argument: &str, state| ToolActivity {
        name: name.into(),
        node: None,
        argument: argument.into(),
        state,
    };
    let view = ActivityView {
        elapsed_seconds: 3,
        tools: vec![
            tool("fs_read", "notes.md", ToolState::Ok),
            tool("web_fetch", "https://example.com/a", ToolState::Failed),
            tool("web_fetch", "https://example.com/lo…", ToolState::Unknown),
            tool("reply_skip", "", ToolState::Running),
        ],
    };
    let card = Plugin::activity("42".into(), None, ActivityUpdate::View(view)).ok_or("card")?;
    let payload = body(&card)?;
    assert_eq!(
        payload["rich_message"]["blocks"][0]["text"],
        json!([
            {"type": "bold", "text": "Working 0:03"},
            "\n✓ ", "fs_read", " ", {"type": "code", "text": "notes.md"},
            "\n✗ ", "web_fetch", " ", "https://example.com/a",
            "\n? ", "web_fetch", " ", {"type": "code", "text": "https://example.com/lo…"},
            "\n▸ ", {"type": "bold", "text": "reply_skip"},
        ])
    );
    Ok(())
}

#[test]
fn epilogues_remove_cancel_controls_and_only_new_cards_notify_silently() -> Result<(), String> {
    let epilogue = ActivityEpilogue {
        elapsed_seconds: 420,
        rounds: 6,
        end: RunEnd::Completed,
        unsent: false,
        excerpt: "Papers found".into(),
    };
    let edit = Plugin::activity(
        "42:7".into(),
        Some("8".into()),
        ActivityUpdate::Epilogue(epilogue.clone()),
    )
    .ok_or("edit")?;
    assert_eq!(edit.url, "/bot/editMessageText");
    let payload = body(&edit)?;
    assert_eq!(payload["message_id"], "8");
    let line = json!([{"type": "paragraph", "text": "✓ 7m, 6 rounds · Papers found"}]);
    assert_eq!(payload["rich_message"]["blocks"], line);
    assert!(payload.get("disable_notification").is_none());
    let create = Plugin::activity("42:7".into(), None, ActivityUpdate::Epilogue(epilogue))
        .ok_or("create")?;
    assert_eq!(create.url, "/bot/sendRichMessage");
    let payload = body(&create)?;
    assert_eq!(payload["message_thread_id"], 7);
    assert_eq!(payload["disable_notification"], true);
    assert_eq!(payload["rich_message"]["blocks"], line);
    assert!(Plugin::activity("42:7".into(), None, ActivityUpdate::Remove).is_none());
    Ok(())
}

#[test]
fn sends_route_both_json_and_multipart_to_the_topic() -> Result<(), String> {
    let send = Plugin::send(
        "42:7".into(),
        Outgoing {
            text: "reply".into(),
            file: None,
        },
    )
    .map_err(|f| f.failure.message)?;
    let payload = body(&send)?;
    assert_eq!(payload["chat_id"], "42");
    assert_eq!(payload["message_thread_id"], 7);
    let send = Plugin::send(
        "42:7".into(),
        Outgoing {
            text: "reply".into(),
            file: Some(FileData {
                name: "data.bin".into(),
                data: vec![1, 2],
            }),
        },
    )
    .map_err(|f| f.failure.message)?;
    let payload = String::from_utf8(send.body.ok_or("multipart")?).map_err(|e| e.to_string())?;
    assert!(payload.contains("name=\"chat_id\"\r\n\r\n42\r\n"));
    assert!(payload.contains("name=\"message_thread_id\"\r\n\r\n7\r\n"));
    Ok(())
}

#[test]
fn missing_topics_and_chats_are_distinct_from_missing_messages() -> Result<(), String> {
    for description in [
        "Bad Request: message thread not found",
        "Bad Request: chat not found",
        "Bad Request: TOPIC_DELETED",
        "Bad Request: TOPIC_ID_INVALID",
    ] {
        let error = json!({"ok": false, "error_code": 400, "description": description}).to_string();
        let fault = Plugin::answered(response(400, error.as_bytes()))
            .err()
            .ok_or("fault")?;
        assert_eq!(fault.failure.code, "channel.conversation_gone");
        assert!(!fault.unknown && !fault.fatal && !fault.failure.retryable);
    }
    let error =
        br#"{"ok":false,"error_code":400,"description":"Bad Request: message to edit not found"}"#;
    let fault = Plugin::answered(response(400, error))
        .err()
        .ok_or("missing message")?;
    assert_eq!(fault.failure.code, "channel.http.400");
    Ok(())
}
