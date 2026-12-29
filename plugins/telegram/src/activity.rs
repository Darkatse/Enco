//! Live cards, typing, epilogues and child topics translated to Bot API requests.
use crate::{
    channel::{Fault, HttpRequest, HttpResponse},
    limits::{SEND_TIMEOUT_MS, TOPIC_NAME_CHARS},
    wire::{answer, conversation, conversation_id, destination, request},
};
use enco_sdk::channel::{ActivityUpdate, ActivityView, CANCEL_LABEL, ToolState, child_title};
use serde::Deserialize;
use serde_json::{Value, json};

/// The icon color given only to topics opened for child Sessions.
const CHILD_TOPIC_ICON_COLOR: i64 = 0xCB86DB;

/// Whether the chat with this ID is a private chat with a user: Telegram gives users positive IDs
/// and groups and channels negative ones.
fn private(chat: &str) -> bool {
    !chat.starts_with('-')
}

pub(super) fn presence(id: String) -> HttpRequest {
    let (chat, thread) = conversation(&id);
    let mut body = destination(chat, thread);
    // Not a message draft: while one shows, some of Telegram's apps hold back what the reader
    // writes.
    body["action"] = json!("typing");
    request("sendChatAction", body, SEND_TIMEOUT_MS)
}

pub(super) fn activity(
    id: String,
    shown: Option<String>,
    update: ActivityUpdate,
) -> Option<HttpRequest> {
    let (chat, thread) = conversation(&id);
    let blocks = match update {
        ActivityUpdate::Remove => {
            let body = json!({"chat_id": chat, "message_id": shown?});
            return Some(request("deleteMessage", body, SEND_TIMEOUT_MS));
        }
        ActivityUpdate::View(view) => card(&view),
        ActivityUpdate::Epilogue(epilogue) => {
            vec![json!({"type": "paragraph", "text": epilogue.text()})]
        }
    };
    let message = json!({"blocks": blocks});
    let (method, body) = if let Some(shown) = shown {
        let body = json!({"chat_id": chat, "message_id": shown, "rich_message": message});
        ("editMessageText", body)
    } else {
        let mut body = destination(chat, thread);
        body["rich_message"] = message;
        body["disable_notification"] = json!(true);
        ("sendRichMessage", body)
    };
    Some(request(method, body, SEND_TIMEOUT_MS))
}

/// The card that shows `view`: its heading, a line per tool with those that run now in bold, and a
/// button that cancels the Run.
///
/// The button is at the left, where it stays while the card's width changes with its lines.
fn card(view: &ActivityView) -> Vec<Value> {
    let bold = |text: String| json!({"type": "bold", "text": text});
    let mut text = vec![bold(view.heading())];
    for tool in &view.tools {
        text.push(json!(format!("\n{} ", tool.mark())));
        text.push(match tool.state {
            ToolState::Running => bold(tool.label()),
            ToolState::Ok | ToolState::Failed | ToolState::Unknown => json!(tool.label()),
        });
        if !tool.argument.is_empty() {
            text.push(json!(" "));
            text.push(argument(&tool.argument));
        }
    }
    let cancel = json!({"text": CANCEL_LABEL, "callback_data": "cancel"});
    vec![
        json!({"type": "paragraph", "text": text}),
        json!({"type": "buttons", "align": "left", "buttons": [cancel]}),
    ]
}

/// A call's argument as code, where Telegram looks for no links: it would take a file name such as
/// `notes.md` for a site. A whole web address is left as text, for the reader to open.
fn argument(value: &str) -> Value {
    let address = value.starts_with("https://") || value.starts_with("http://");
    if address && !value.ends_with('…') {
        json!(value)
    } else {
        json!({"type": "code", "text": value})
    }
}

/// Child topics open only in private chats. Telegram refuses one when the owner has not turned on
/// topics for the bot, and `opened` gives that failure.
pub(super) fn open(beside: String, session: Vec<String>) -> Option<HttpRequest> {
    let (chat, _) = conversation(&beside);
    if !private(chat) {
        return None;
    }
    Some(request(
        "createForumTopic",
        json!({
            "chat_id": chat,
            "name": child_title(&session, TOPIC_NAME_CHARS),
            "icon_color": CHILD_TOPIC_ICON_COLOR,
        }),
        SEND_TIMEOUT_MS,
    ))
}

pub(super) fn opened(beside: String, response: HttpResponse) -> Result<String, Fault> {
    #[derive(Deserialize)]
    struct Topic {
        message_thread_id: i64,
    }
    let topic: Topic = answer("createForumTopic", response)?;
    let (chat, _) = conversation(&beside);
    Ok(conversation_id(chat, Some(topic.message_thread_id)))
}

/// A topic in a private chat cannot be closed, so putting it away deletes it.
pub(super) fn close(id: String) -> Option<HttpRequest> {
    let (chat, thread) = conversation(&id);
    let thread = thread?;
    Some(request(
        "deleteForumTopic",
        json!({"chat_id": chat, "message_thread_id": thread}),
        SEND_TIMEOUT_MS,
    ))
}
