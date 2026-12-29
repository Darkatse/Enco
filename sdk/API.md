<!-- Generated from rustdoc by `cargo xtask docs`. Do not edit. -->
# crate `enco_sdk`

`src/lib.rs`

Rust bindings, world exports, and shared schema, protocol and channel helpers for plugins.

The host writes this crate to `sdk/` in every home, replacing any edits there; plugins depend on
it by path.

- module `bindings` — Types and host functions generated from the WIT.
- module `channel` — What every channel mapper shares: commands, decoded content, what attachments are called, the activity card's wording and `multipart/form-data` uploads.
- module `host` — Host-owned configuration, logging and transport, which only tool plugins import.
- module `protocol` — Pure helpers for Provider and decision mappers: the request a service needs, what its response means, and the owner's options merged into the request.
- module `types` — Canonical data exchanged between the host and plugins.
- macro `export` — Export `$implementation` as the plugin for one world: `completion`, `provider` (completion and embedding), `decision`, `tools`, `composer` or `channel`.
- fn `input_schema` — The canonical schema of `T`, used by tool arguments and composer options.
- fn `parse_arguments` — Parse a tool call's `input` into `T`; a failure has code `tool.invalid_arguments` and is not retryable.
- fn `parse_options` — Parse normalized composer options into the type that generated their schema.
- fn `source_hash` — The lowercase BLAKE3 digest of source text before the composer formats it.

Re-exports `wit_bindgen`.

## macro `export`

`src/lib.rs`

```rust
macro_rules! export {
    (completion, $implementation:ident) => { ... };
    (provider, $implementation:ident) => { ... };
    (decision, $implementation:ident) => { ... };
    (tools, $implementation:ident) => { ... };
    (composer, $implementation:ident) => { ... };
    (channel, $implementation:ident) => { ... };
    (@provider $world:literal, $implementation:ident) => { ... };
    (@bindings $world:literal, $implementation:ident, [$($derives:path),*], $($types:tt)*) => { ... };
}
```

Export `$implementation` as the plugin for one world: `completion`, `provider` (completion and
embedding), `decision`, `tools`, `composer` or `channel`.

Call it in a crate in `plugins/<name>` that depends on this SDK as `enco_sdk`. It defines a
`bindings` module beside the call, whose `exports` hold the `Guest` traits to implement; the
WIT is read from `../../sdk/wit`. The traits take the SDK's own types where it has helpers for
them, such as `protocol::Request`, `channel::Action` and `channel::CommandKind`; name
those from the SDK, not from `bindings`.

## fn `input_schema`

`src/lib.rs`

```rust
pub fn input_schema<T: schemars::JsonSchema>() -> serde_json::Value
```

The canonical schema of `T`, used by tool arguments and composer options.

Return it as JSON text from a tool's `types::ToolSpec` or a composer's `options-schema`.
Field docs become the parameter descriptions the model reads. Every struct in `T` needs
`#[serde(deny_unknown_fields)]`, because the host accepts only closed objects. Maps, sets and
recursive types fall outside the subset the host accepts, so a plugin that uses them fails to
load.

## fn `parse_arguments`

`src/lib.rs`

```rust
pub fn parse_arguments<T: serde::de::DeserializeOwned>(input: &str) -> Result<T, types::Failure>
```

Parse a tool call's `input` into `T`; a failure has code `tool.invalid_arguments` and is not
retryable.

The host has already checked `input` against the tool's declared schema, so this fails only on
rules the type enforces itself, such as a custom `Deserialize`.

## fn `parse_options`

`src/lib.rs`

```rust
pub fn parse_options<T: serde::de::DeserializeOwned>(input: &str) -> Result<T, types::Failure>
```

Parse normalized composer options into the type that generated their schema.

The host has already checked the options; custom deserialization failures are `compose.failed`.

## fn `source_hash`

`src/lib.rs`

```rust
pub fn source_hash(text: &str) -> String
```

The lowercase BLAKE3 digest of source text before the composer formats it.

# module `enco_sdk::bindings`

`src/lib.rs`

Types and host functions generated from the WIT.

Plugins built with `export!` use these same types, so values pass between a plugin and
`protocol` or `channel` as they are.

- module `bindings::enco` — (no summary)
- module `bindings::exports` — (no summary)

# module `enco_sdk::channel`

`src/channel.rs`

What every channel mapper shares: commands, decoded content, what attachments are called, the
activity card's wording and `multipart/form-data` uploads.

Each protocol marks commands and lays the card out its own way; the names, meanings and words
are the same everywhere. `export!` gives a channel plugin these same types, so
name them from here.

- enum `channel::Action` — What an incoming message asks for, whatever the protocol's command syntax.
- struct `channel::ActivityEpilogue` — How a Run turned out, left in place of its view where the view was only for display.
- enum `channel::ActivityUpdate` — What to do with a Run's view.
- struct `channel::ActivityView` — What the Agent is doing while a Run goes on.
- struct `channel::Attachment` — An attachment, by the protocol's locator for fetching its bytes.
- enum `channel::AttachmentKind` — What an attachment is, called the same way by every mapper when the protocol gives no filename people see.
- enum `channel::CommandKind` — The commands the host understands.
- struct `channel::Content` — The text and attachments of a message.
- enum `channel::ConversationName` — A conversation's name, as far as the protocol carries it.
- struct `channel::FormPart` — One part of a `multipart/form-data` body.
- struct `channel::Quote` — Messages shown inside another message.
- enum `channel::Quoted` — The quoted content, as far as the protocol carries it.
- struct `channel::QuotedMessage` — A message shown inside another, as the protocol showed it.
- enum `channel::RunEnd` — same as `types::RunEnd`
- struct `channel::ToolActivity` — One tool call shown in an activity view.
- enum `channel::ToolState` — Where a tool call stands.
- fn `channel::child_title` — A child's full Session name joined with ` › `, shortened to `max_chars` characters with an ellipsis.
- fn `channel::decode_part` — `value` decoded as a `T`; absent when it is not one, and `unviewable` gains `what` as an `invalid_part` of `protocol`.
- fn `channel::invalid_part` — A part of a message that breaks `protocol`'s rules, such as `Discord`, kept as `what` and unavailable because of `error`; the rest of the message stays.
- fn `channel::multipart` — Encode `parts` in order as `multipart/form-data`, returning the `content-type` header value and the body.
- fn `channel::typed_command` — The command typed at the start of `text`, as its name and the rest as its argument; absent when `text` starts otherwise.
- const `channel::CANCEL_LABEL` — The label of the activity card's button that cancels the Run.

## enum `channel::Action`

`src/lib.rs`

```rust
pub enum Action {
    Message(Content),
    Sessions,
    SelectSession(String),
    Cancel,
    Backtrack,
    Everyone(::core::option::Option<bool>),
    Halt(::core::option::Option<String>),
    Archive(::core::option::Option<String>),
    Takeover(::core::option::Option<String>),
    Status,
    Compact,
    Clear,
}
```

What an incoming message asks for, whatever the protocol's command syntax.

- `Message` — A message for the conversation's Session.

  It says something: it has a text that is not blank, an attachment, a part that cannot be
  shown, or a quote.
- `Sessions` — List the Sessions to choose from.
- `SelectSession` — Route this conversation to the named Session.
- `Cancel` — Stop the work the conversation's Session is doing.
- `Backtrack` — Take the conversation back to the message `reply-to` names.
- `Everyone` — Open this group to everyone or close it to the owner only; absent reports which.
- `Halt` — Halt the named Session and its descendants, or the conversation's Session when absent.
- `Archive` — Archive the named Session and its descendants, or list archivable Sessions when absent.
- `Takeover` — Take over the named root Session and its descendants, or list those there are to take
  over when absent.
- `Status` — Show the conversation's Session and its context.
- `Compact` — Compact the conversation's history when its Session's next Run starts.
- `Clear` — Start the conversation over; its earlier messages stay recorded.

Implements:

```rust
impl Clone for Action
impl Debug for Action
impl PartialEq for Action
```

## struct `channel::ActivityEpilogue`

`src/lib.rs`

```rust
pub struct ActivityEpilogue {
    pub elapsed_seconds: u32,
    pub rounds: u32,
    pub end: RunEnd,
    pub unsent: bool,
    pub excerpt: String,
}
```

How a Run turned out, left in place of its view where the view was only for display.

- `elapsed_seconds` — Seconds the Run took.
- `rounds` — The Rounds it used.
- `end` — How it ended.
- `unsent` — Whether it finished without sending its last reply.
- `excerpt` — The first line of its last reply, sent or not, shortened by the host; empty when it has
  none.

### `channel::ActivityEpilogue::text`

`src/channel.rs`

```rust
pub fn text(&self) -> String
```

The epilogue's line: the outcome's mark, the time and Rounds the Run took, then ` · ` and
its reply's first line.

A reply that was not sent is marked `not sent:`. The time keeps its units, such as `45s`, `7m 3s` or `2h 5m`: on a line of its own, `7:03`
would read as a time of day.

Implements:

```rust
impl Clone for ActivityEpilogue
impl Debug for ActivityEpilogue
impl PartialEq for ActivityEpilogue
```

## enum `channel::ActivityUpdate`

`src/lib.rs`

```rust
pub enum ActivityUpdate {
    View(ActivityView),
    Epilogue(ActivityEpilogue),
    Remove,
}
```

What to do with a Run's view.

- `View` — Show or refresh the live view.
- `Epilogue` — End the view with the Run's epilogue: rewrite the view, or create one when none is
  shown.
- `Remove` — Remove the view.

Implements:

```rust
impl Clone for ActivityUpdate
impl Debug for ActivityUpdate
impl PartialEq for ActivityUpdate
```

## struct `channel::ActivityView`

`src/lib.rs`

```rust
pub struct ActivityView {
    pub elapsed_seconds: u32,
    pub tools: Vec<ToolActivity>,
}
```

What the Agent is doing while a Run goes on.

- `elapsed_seconds` — Seconds since the Run started.
- `tools` — The Run's latest tool calls, oldest first.

### `channel::ActivityView::heading`

`src/channel.rs`

```rust
pub fn heading(&self) -> String
```

The activity card's heading: `Working` and the elapsed `m:ss`.

### `channel::ActivityView::text`

`src/channel.rs`

```rust
pub fn text(&self) -> String
```

The activity card as plain text: its heading, then a line per tool with its mark, its label
and, after ` · `, its argument when it has one.

Implements:

```rust
impl Clone for ActivityView
impl Debug for ActivityView
impl PartialEq for ActivityView
```

## struct `channel::Attachment`

`src/lib.rs`

```rust
pub struct Attachment {
    pub name: String,
    pub locator: String,
}
```

An attachment, by the protocol's locator for fetching its bytes.

- `name` — What it is called: the filename the protocol shows people, or what it is, such as
  `voice message`, when there is none.

  It carries no extension the protocol does not give, and describes the attachment when
  it cannot be fetched.
- `locator` — The opaque locator passed to `fetch`.

Implements:

```rust
impl Clone for Attachment
impl Debug for Attachment
impl PartialEq for Attachment
```

## enum `channel::AttachmentKind`

`src/channel.rs`

```rust
pub enum AttachmentKind {
    Image,
    VoiceMessage,
    Audio,
    Video,
    VideoMessage,
    Animation,
    Sticker,
    File,
}
```

What an attachment is, called the same way by every mapper when the protocol gives no
filename people see.

- `Image` — A picture, such as a photo.
- `VoiceMessage` — A recorded voice message.
- `Audio` — A sound file, such as music.
- `Video` — A video file.
- `VideoMessage` — A short round video recorded in the chat, such as Telegram's video note.
- `Animation` — A silent looping clip, such as a GIF.
- `Sticker` — An image or animation sent as a sticker from a sticker set.
- `File` — Any other file.

### `channel::AttachmentKind::name`

```rust
pub fn name(self) -> &'static str
```

What an attachment of this kind is called, such as `voice message`.

Implements:

```rust
impl Clone for AttachmentKind
impl Copy for AttachmentKind
impl Debug for AttachmentKind
impl Eq for AttachmentKind
impl PartialEq for AttachmentKind
```

## enum `channel::CommandKind`

`src/lib.rs`

```rust
pub enum CommandKind {
    Session,
    Cancel,
    Backtrack,
    Everyone,
    Halt,
    Archive,
    Takeover,
    Status,
    Compact,
    Clear,
}
```

The commands the host understands.

- `Session` — List the Sessions, or switch to the one named after it.
- `Cancel` — Stop the work of the conversation's Session.
- `Backtrack` — Go back to the message the command replies to.
- `Everyone` — Open the group to everyone, or close it to the owner only.
- `Halt` — Halt the named Session and its descendants, or the conversation's Session when no name
  follows.
- `Archive` — Archive the named Session and its descendants; with no name, list the Sessions that
  can be archived and archive nothing.
- `Takeover` — Take over the named root Session and its descendants from a node that is out of reach;
  with no name, list those there are to take over and take over nothing.
- `Status` — Show the conversation's Session and its context.
- `Compact` — Compact the conversation's history when its Session's next Run starts.
- `Clear` — Start the conversation over; its earlier messages stay recorded.

### `channel::CommandKind::name`

`src/channel.rs`

```rust
pub fn name(self) -> &'static str
```

The shared name, without a leading `/` or a protocol's decoration.

### `channel::CommandKind::from_name`

`src/channel.rs`

```rust
pub fn from_name(name: &str) -> Option<Self>
```

The command with this exact, case-sensitive name; unknown names are ordinary text.

### `channel::CommandKind::action`

`src/channel.rs`

```rust
pub fn action(self, argument: &str) -> Option<Action>
```

What the command asks for with `argument`, compared without surrounding whitespace;
unknown arguments are ordinary text.

Implements:

```rust
impl Clone for CommandKind
impl Copy for CommandKind
impl Debug for CommandKind
impl Eq for CommandKind
impl Ord for CommandKind
impl PartialEq for CommandKind
impl PartialOrd for CommandKind
```

## struct `channel::Content`

`src/lib.rs`

```rust
pub struct Content {
    pub text: String,
    pub attachments: Vec<Attachment>,
    pub unviewable: Vec<Unviewable>,
    pub quote: ::core::option::Option<Quote>,
}
```

The text and attachments of a message.

- `text` — What the sender wrote as people in the chat see it; mentions use names where the
  protocol supplies them, and a leading mention of this bot is left out.
- `attachments` — Its attachments in order; the host fetches each and keeps it as an image or a file.
- `unviewable` — Parts of the content that cannot be shown, and why.
- `quote` — The messages it replies to or forwards, when it does.

### `channel::Content::is_empty`

`src/channel.rs`

```rust
pub fn is_empty(&self) -> bool
```

Whether it says nothing, so that it is no message for a Session: no attachments or quote,
and a text that is blank at most.

Implements:

```rust
impl Clone for Content
impl Debug for Content
impl Default for Content
impl PartialEq for Content
```

## enum `channel::ConversationName`

`src/lib.rs`

```rust
pub enum ConversationName {
    Name(String),
    Fetch(String),
}
```

A conversation's name, as far as the protocol carries it.

- `Name` — The nonempty name, carried with the message.
- `Fetch` — Fetch this nonempty locator to obtain it; the fetch ends with `fetch-step.name`.

Implements:

```rust
impl Clone for ConversationName
impl Debug for ConversationName
impl PartialEq for ConversationName
```

## struct `channel::FormPart`

`src/channel.rs`

```rust
pub struct FormPart<'a> {
    pub name: &'a str,
    pub filename: Option<&'a str>,
    pub content_type: Option<&'a str>,
    pub data: &'a [u8],
}
```

One part of a `multipart/form-data` body.

- `name` — The form field's name.
- `filename` — The uploaded file's name, sent with `\r`, `\n` and `"` percent-encoded; absent for a field
  that is not a file.
- `content_type` — The part's `Content-Type`; absent leaves the receiver's default, `text/plain`.
- `data` — The part's bytes, sent as they are.

## struct `channel::Quote`

`src/lib.rs`

```rust
pub struct Quote {
    pub kind: QuoteKind,
    pub messages: Quoted,
}
```

Messages shown inside another message.

- `kind` — Whether the message replies to them or forwards them.
- `messages` — The messages, or how to get them.

Implements:

```rust
impl Clone for Quote
impl Debug for Quote
impl PartialEq for Quote
```

## enum `channel::Quoted`

`src/lib.rs`

```rust
pub enum Quoted {
    Messages(Vec<QuotedMessage>),
    Fetch(String),
    Unavailable(String),
}
```

The quoted content, as far as the protocol carries it.

- `Messages` — Carried in the message itself: at least one, the first at depth 0, each nested at most
  one level below the one before.
- `Fetch` — Fetch this locator to obtain the messages.
- `Unavailable` — Why the protocol cannot give the messages.

Implements:

```rust
impl Clone for Quoted
impl Debug for Quoted
impl PartialEq for Quoted
```

## struct `channel::QuotedMessage`

`src/lib.rs`

```rust
pub struct QuotedMessage {
    pub depth: u8,
    pub sender: ::core::option::Option<String>,
    pub sender_name: ::core::option::Option<String>,
    pub conversation_name: ::core::option::Option<String>,
    pub sent_at: ::core::option::Option<Datetime>,
    pub text: String,
    pub attachments: Vec<Attachment>,
    pub unviewable: Vec<Unviewable>,
}
```

A message shown inside another, as the protocol showed it.

- `depth` — Nesting depth, starting at zero; nested forwards follow their parent one level deeper.
- `sender` — The sender's ID, when the protocol reports one.
- `sender_name` — The sender's display name, when reported.
- `conversation_name` — The name of the original conversation, when it was elsewhere and the protocol names it.
- `sent_at` — When it was first sent, when reported.
- `text` — What the sender wrote as people in the chat see it, mentions of this bot included.
- `attachments` — Its attachments, by their protocol locators.
- `unviewable` — Content that could not be shown, and why.

### `channel::QuotedMessage::new`

`src/channel.rs`

```rust
pub fn new(depth: u8, content: Content) -> Self
```

`content` shown `depth` forwards deep, with no sender, conversation or time yet.

A quote inside `content` is left out: a quoted message's own quotes are not shown.

### `channel::QuotedMessage::invalid`

`src/channel.rs`

```rust
pub fn invalid(depth: u8, why: Unviewable) -> Self
```

A message `depth` forwards deep that could not be decoded, showing only `why`.

Implements:

```rust
impl Clone for QuotedMessage
impl Debug for QuotedMessage
impl PartialEq for QuotedMessage
```

## struct `channel::ToolActivity`

`src/lib.rs`

```rust
pub struct ToolActivity {
    pub name: String,
    pub node: ::core::option::Option<String>,
    pub state: ToolState,
    pub argument: String,
}
```

One tool call shown in an activity view.

- `name` — The tool's name, as the model calls it.
- `node` — The name of the other node that runs the call; absent when it runs on the node the
  Session is on.
- `state` — Where the call stands.
- `argument` — The value of the first argument that the call's schema requires, which says what the call
  is about; empty when it requires none.

  It is on one line, and one that the host shortened ends in `…`.

### `channel::ToolActivity::mark`

`src/channel.rs`

```rust
pub fn mark(&self) -> &'static str
```

The mark of where the call stands: `▸` running, `✓` ok, `✗` failed or `?` unknown.

### `channel::ToolActivity::label`

`src/channel.rs`

```rust
pub fn label(&self) -> String
```

The tool's name, followed by ` on ` and the node when another runs it.

Implements:

```rust
impl Clone for ToolActivity
impl Debug for ToolActivity
impl PartialEq for ToolActivity
```

## enum `channel::ToolState`

`src/lib.rs`

```rust
pub enum ToolState {
    Running,
    Ok,
    Failed,
    Unknown,
}
```

Where a tool call stands.

- `Running` — The call has started and has no settlement yet.
- `Ok` — It succeeded.
- `Failed` — The call finished with a known failure.
- `Unknown` — It may have taken effect, but its result is not known.

Implements:

```rust
impl Clone for ToolState
impl Copy for ToolState
impl Debug for ToolState
impl Eq for ToolState
impl Ord for ToolState
impl PartialEq for ToolState
impl PartialOrd for ToolState
```

## fn `channel::child_title`

`src/channel.rs`

```rust
pub fn child_title(session: &[String], max_chars: usize) -> String
```

A child's full Session name joined with ` › `, shortened to `max_chars` characters with an ellipsis.

`max_chars` must be positive.

## fn `channel::decode_part`

`src/channel.rs`

```rust
pub fn decode_part<T: DeserializeOwned>(protocol: &str, what: &str, value: &serde_json::Value, unviewable: &mut Vec<crate::types::Unviewable>) -> Option<T>
```

`value` decoded as a `T`; absent when it is not one, and `unviewable` gains `what` as an
`invalid_part` of `protocol`.

## fn `channel::invalid_part`

`src/channel.rs`

```rust
pub fn invalid_part(protocol: &str, what: &str, error: impl Display) -> crate::types::Unviewable
```

A part of a message that breaks `protocol`'s rules, such as `Discord`, kept as `what` and
unavailable because of `error`; the rest of the message stays.

## fn `channel::multipart`

`src/channel.rs`

```rust
pub fn multipart(parts: &[FormPart<'_>]) -> (String, Vec<u8>)
```

Encode `parts` in order as `multipart/form-data`, returning the `content-type` header value and
the body.

The boundary occurs in no part's name, file name or bytes.

## fn `channel::typed_command`

`src/channel.rs`

```rust
pub fn typed_command(text: &str) -> Option<(&str, &str)>
```

The command typed at the start of `text`, as its name and the rest as its argument; absent
when `text` starts otherwise.

The name follows a half-width `/` up to the first whitespace and keeps any decoration the
protocol adds, such as Telegram's `@bot`.

## const `channel::CANCEL_LABEL`

`src/channel.rs`

```rust
pub const CANCEL_LABEL: &str = "Cancel";
```

The label of the activity card's button that cancels the Run.

# module `enco_sdk::protocol`

`src/protocol.rs`

Pure helpers for Provider and decision mappers: the request a service needs, what its response
means, and the owner's options merged into the request.

OpenAI-compatible Chat Completions and embeddings are in `chat`, and what streamed
completions share is in `stream`. A mapper imports nothing: it returns the request, and the
host sends it to the endpoint and hands the whole response back, whatever its status.

- module `protocol::chat` — OpenAI-compatible Chat Completions and embeddings, as the pure encode and decode a Provider exports.
- module `protocol::stream` — Streamed completions: the request that asks for a stream, the server-sent events it brings back, and the failures a stream reports on the way.
- module `protocol::types` — same as `types`
- struct `protocol::Call` — A call, the ID it goes out under, and the tool message that answers it.
- enum `protocol::CompleteError` — Why `decode` returned no completion.
- struct `protocol::Completion` — A completed model attempt.
- struct `protocol::HttpRequest` — same as `types::HttpRequest`
- struct `protocol::HttpResponse` — same as `types::HttpResponse`
- struct `protocol::Overflow` — same as `types::Overflow`
- struct `protocol::Request` — The frozen messages, disclosed tools and output budget for one completion.
- struct `protocol::Settings` — same as `types::Settings`
- enum `protocol::StopReason` — The service-reported reason that generation stopped.
- enum `protocol::Turn` — A request's messages grouped as a protocol sends them.
- struct `protocol::Usage` — same as `types::Usage`
- fn `protocol::answer` — What a completion response means: the JSON of its reply, an overflow, or a failure.
- fn `protocol::apply_options` — Merge `raw`, a JSON object of caller options, into `body`; options may only add fields, and never one named in `reserved`.
- fn `protocol::bad` — A non-retryable `provider.bad_response` failure: the reply is malformed or not what the protocol promises.
- fn `protocol::bad_request` — A non-retryable `provider.bad_request` failure: the request cannot succeed as written.
- fn `protocol::call_id` — The ID of the `index`th call of the assistant message at `position` when rebuilt from parts.
- fn `protocol::carries` — Whether service fields carry anything: in JSON, `null` and an empty list or object mean the same as an absent field.
- fn `protocol::embeddings` — `vectors` as the embeddings of `count` inputs, checked against the protocol's promise.
- fn `protocol::empty_config` — Accept only `{}` as the plugin's configuration; anything else fails with `config.invalid`.
- fn `protocol::extras` — What `wire` carries beyond `canonical`, in the shape of `wire`: the fields `canonical` lacks, and below the fields both have, what differs there.
- fn `protocol::failure` — A failure with the given code; `retryable` means the same request may succeed later.
- fn `protocol::json` — The JSON of a successful response, or the failure its status means (`status_failure`).
- fn `protocol::merge` — Add `overlay` to `base`, failing wherever both set a value.
- fn `protocol::number_after` — The whole number that follows `marker` in a service's message, such as a token limit it states in prose.
- fn `protocol::post_json` — A POST of `body` as JSON to `url`.
- fn `protocol::turns` — The turns of `messages`.
- const `protocol::COMPLETION_TIMEOUT_MS` — How long a completion request that is not streamed may take, in milliseconds.
- const `protocol::EMBEDDING_TIMEOUT_MS` — How long an embedding request may take, in milliseconds.

## struct `protocol::Call`

`src/protocol.rs`

```rust
pub struct Call<'a> {
    pub id: String,
    pub call: &'a types::ToolCall,
    pub message: &'a types::Message,
    pub result: &'a types::ToolResult,
}
```

A call, the ID it goes out under, and the tool message that answers it.

- `id` — The ID the call and its result share.

  A message with an extension goes out whole, as its plugin stored it, so its calls keep the
  service's IDs, even empty ones; a call rebuilt from canonical parts takes `call_id`.
- `call` — The call as the assistant message holds it, whose own `id` may be empty.
- `message` — The tool message that answers it: its result, then any images.
- `result` — The result that message starts with.

## enum `protocol::CompleteError`

`src/lib.rs`

```rust
pub enum CompleteError {
    Failed(Failure),
    Overflow(Overflow),
}
```

Why `decode` returned no completion.

- `Failed` — The request failed.
- `Overflow` — The service turned the request away as too large; a smaller request may succeed.

Implements:

```rust
impl Clone for CompleteError
impl Debug for CompleteError
impl Display for CompleteError
impl Error for CompleteError
impl PartialEq for CompleteError
```

## struct `protocol::Completion`

`src/lib.rs`

```rust
pub struct Completion {
    pub message: Message,
    pub usage: Usage,
    pub stop_reason: StopReason,
}
```

A completed model attempt.

Canonical parts are text, tool calls and extensions; generated images stay in extensions.

- `message` — The reply, with the `assistant` role.
- `usage` — What the attempt cost in tokens.
- `stop_reason` — Why generation stopped.

Implements:

```rust
impl Clone for Completion
impl Debug for Completion
impl PartialEq for Completion
```

## struct `protocol::Request`

`src/lib.rs`

```rust
pub struct Request {
    pub messages: Vec<Message>,
    pub tools: Vec<ToolSpec>,
    pub max_output_tokens: u32,
}
```

The frozen messages, disclosed tools and output budget for one completion.

User messages may include images; tool messages contain one result followed by any images.
The calls of each assistant message are answered right after it, one tool message per call,
whose result carries the call's `id`.

- `messages` — The messages, in order.
- `tools` — The tools the model may call.
- `max_output_tokens` — The most tokens the reply may use.

Implements:

```rust
impl Clone for Request
impl Debug for Request
impl PartialEq for Request
```

## enum `protocol::StopReason`

`src/lib.rs`

```rust
pub enum StopReason {
    EndTurn,
    ToolCalls,
    MaxTokens,
    Other,
}
```

The service-reported reason that generation stopped.

Implements:

```rust
impl Clone for StopReason
impl Copy for StopReason
impl Debug for StopReason
impl Eq for StopReason
impl Ord for StopReason
impl PartialEq for StopReason
impl PartialOrd for StopReason
```

## enum `protocol::Turn`

`src/protocol.rs`

```rust
pub enum Turn<'a> {
    Message(&'a types::Message),
    Assistant {
        message: &'a types::Message,
        position: usize,
        calls: Vec<Call<'a>>,
    },
}
```

A request's messages grouped as a protocol sends them.

System and user messages stand alone, and each assistant message comes with the tool messages
after it, which answer its calls.

- `Message` — A system or user message.
- `Assistant` — An assistant message at `position` in the request, and each of its calls in order.
  - `message` — The assistant message.
  - `position` — Its index among the request's messages, from which `call_id` names its calls.
  - `calls` — Its calls in order, each with the result that answers it.

## fn `protocol::answer`

`src/protocol.rs`

```rust
pub fn answer(response: &HttpResponse, read: impl FnOnce(&serde_json::Value) -> Option<Overflow>, fold: impl FnOnce(Vec<stream::Event>) -> Result<serde_json::Value, CompleteError>) -> Result<serde_json::Value, CompleteError>
```

What a completion response means: the JSON of its reply, an overflow, or a failure.

A successful response in the `text/event-stream` media type is a stream: `stream::events`
reads it and `fold` turns its events into the JSON the same reply has as one response, or into
the error the stream reported. Any other successful response is that JSON itself. So a stream,
a reply sent whole and a response recorded before streaming read the same way.

A refusal is the failure `json` describes, unless the service turned the request away as too
large. `read` is the protocol's reading of a refusal's JSON: an overflow it recognizes, with
the numbers the service gave. An HTTP 413 is an overflow even when `read` recognizes nothing,
since the status itself says the request is too large.

## fn `protocol::apply_options`

`src/protocol.rs`

```rust
pub fn apply_options(body: &mut serde_json::Value, raw: &str, reserved: &[&str]) -> Result<(), types::Failure>
```

Merge `raw`, a JSON object of caller options, into `body`; options may only add fields, and
never one named in `reserved`.

A conflict or invalid JSON fails as `provider.bad_request`.

## fn `protocol::bad`

`src/protocol.rs`

```rust
pub fn bad(message: impl Into<String>) -> types::Failure
```

A non-retryable `provider.bad_response` failure: the reply is malformed or not what the protocol
promises.

## fn `protocol::bad_request`

`src/protocol.rs`

```rust
pub fn bad_request(message: impl Into<String>) -> types::Failure
```

A non-retryable `provider.bad_request` failure: the request cannot succeed as written.

## fn `protocol::call_id`

`src/protocol.rs`

```rust
pub fn call_id(call: &types::ToolCall, position: usize, index: usize) -> String
```

The ID of the `index`th call of the assistant message at `position` when rebuilt from parts.

It is the service's own, or `call_{position}_{index}` when it gave none.

## fn `protocol::carries`

`src/protocol.rs`

```rust
pub fn carries(value: &serde_json::Value) -> bool
```

Whether service fields carry anything: in JSON, `null` and an empty list or object mean the
same as an absent field.

## fn `protocol::embeddings`

`src/protocol.rs`

```rust
pub fn embeddings(count: u32, vectors: Vec<Vec<f32>>) -> Result<Vec<Vec<f32>>, types::Failure>
```

`vectors` as the embeddings of `count` inputs, checked against the protocol's promise.

They are one nonempty vector of finite numbers per input, all of one width; otherwise the
service's reply is `provider.bad_response`.

## fn `protocol::empty_config`

`src/protocol.rs`

```rust
pub fn empty_config(config: &str) -> Result<(), types::Failure>
```

Accept only `{}` as the plugin's configuration; anything else fails with `config.invalid`.

Use it in plugins whose endpoint, model and options all arrive with each call's `Settings`.

## fn `protocol::extras`

`src/protocol.rs`

```rust
pub fn extras(wire: serde_json::Value, canonical: &serde_json::Value) -> serde_json::Map<String, serde_json::Value>
```

What `wire` carries beyond `canonical`, in the shape of `wire`: the fields `canonical` lacks,
and below the fields both have, what differs there.

## fn `protocol::failure`

`src/protocol.rs`

```rust
pub fn failure(code: &str, message: impl Into<String>, retryable: bool) -> types::Failure
```

A failure with the given code; `retryable` means the same request may succeed later.

## fn `protocol::json`

`src/protocol.rs`

```rust
pub fn json(response: &HttpResponse) -> Result<serde_json::Value, types::Failure>
```

The JSON of a successful response, or the failure its status means (`status_failure`).

A successful body that is not JSON is `provider.bad_response`.

## fn `protocol::merge`

`src/protocol.rs`

```rust
pub fn merge(base: &mut serde_json::Value, overlay: serde_json::Value) -> Result<(), String>
```

Add `overlay` to `base`, failing wherever both set a value.

This is the one rule for adding JSON a plugin did not write to JSON it did: objects merge key
by key and take the keys `base` lacks, equal-length arrays merge by position, and anything
else, `null` included, is a conflict reported by its dotted path.

## fn `protocol::number_after`

`src/protocol.rs`

```rust
pub fn number_after(message: &str, marker: &str) -> Option<u64>
```

The whole number that follows `marker` in a service's message, such as a token limit it
states in prose.

## fn `protocol::post_json`

`src/protocol.rs`

```rust
pub fn post_json(url: impl Into<String>, body: &serde_json::Value, timeout_ms: Option<u32>) -> HttpRequest
```

A POST of `body` as JSON to `url`.

A mapper gives a path starting with `/`, which the host joins to the endpoint. `None` for
`timeout_ms` means the host's default.

## fn `protocol::turns`

`src/protocol.rs`

```rust
pub fn turns(messages: &[types::Message]) -> Result<Vec<Turn<'_>>, types::Failure>
```

The turns of `messages`.

A call and its result pair by the service's ID, or in order among the calls it gave none. The
host sends a tool message only right after the assistant message whose call it answers, with
a result for every call; a request that breaks this is `provider.bad_request`.

## const `protocol::COMPLETION_TIMEOUT_MS`

`src/protocol.rs`

```rust
pub const COMPLETION_TIMEOUT_MS: u32 = 600_000;
```

How long a completion request that is not streamed may take, in milliseconds.

Ten minutes is the default of Anthropic's and OpenAI's own clients: such a reply arrives only
once it is complete, and a long one takes minutes.

## const `protocol::EMBEDDING_TIMEOUT_MS`

`src/protocol.rs`

```rust
pub const EMBEDDING_TIMEOUT_MS: u32 = 30_000;
```

How long an embedding request may take, in milliseconds.

# module `enco_sdk::host`

`src/lib.rs`

Host-owned configuration, logging and transport, which only tool plugins import.

- enum `host::HttpErrorKind` — Classifies failures while constructing, sending or reading an HTTP request.
- struct `host::HttpFailure` — Transport failure.
- enum `host::LogLevel` — Severity attached to a plugin diagnostic.
- fn `host::config` — The configuration registered with the code serving this invocation, excluding credential mappings.
- fn `host::http` — Send a request and collect its response; non-2xx statuses are returned as responses.
- fn `host::log` — Write a diagnostic to the host log.
- type `host::HttpRequest` — (no summary)
- type `host::HttpResponse` — (no summary)
- type `host::Json` — (no summary)

## enum `host::HttpErrorKind`

`src/lib.rs`

```rust
pub enum HttpErrorKind {
    InvalidRequest,
    Connect,
    Timeout,
    Body,
    TooLarge,
    Other,
}
```

Classifies failures while constructing, sending or reading an HTTP request.

Implements:

```rust
impl Clone for HttpErrorKind
impl Copy for HttpErrorKind
impl Debug for HttpErrorKind
impl Eq for HttpErrorKind
impl Ord for HttpErrorKind
impl PartialEq for HttpErrorKind
impl PartialOrd for HttpErrorKind
```

## struct `host::HttpFailure`

`src/lib.rs`

```rust
pub struct HttpFailure {
    pub kind: HttpErrorKind,
    pub message: String,
    pub request_sent: bool,
}
```

Transport failure.

- `kind` — The stage that failed.
- `message` — What went wrong.
- `request_sent` — Whether the request may have reached the peer.

Implements:

```rust
impl Clone for HttpFailure
impl Debug for HttpFailure
impl Display for HttpFailure
impl Error for HttpFailure
impl PartialEq for HttpFailure
```

## enum `host::LogLevel`

`src/lib.rs`

```rust
pub enum LogLevel {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
}
```

Severity attached to a plugin diagnostic.

Implements:

```rust
impl Clone for LogLevel
impl Copy for LogLevel
impl Debug for LogLevel
impl Eq for LogLevel
impl Ord for LogLevel
impl PartialEq for LogLevel
impl PartialOrd for LogLevel
```

## fn `host::config`

`src/lib.rs`

```rust
pub fn config() -> Json
```

The configuration registered with the code serving this invocation, excluding credential
mappings.

## fn `host::http`

`src/lib.rs`

```rust
pub async fn http(request: HttpRequest) -> ::core::result::Result<HttpResponse, HttpFailure>
```

Send a request and collect its response; non-2xx statuses are returned as responses.

The host attaches declared credentials only to the bound origin (scheme, host and port),
overriding the matching request header. Redirects are followed only within that origin.
Cross-origin redirects are returned unchanged. Credential values in response headers,
bodies and failures are replaced with [redacted:<secret name>].
Encoded forms of a credential (such as base64) are not redacted.

## fn `host::log`

`src/lib.rs`

```rust
pub fn log(level: LogLevel, message: &str)
```

Write a diagnostic to the host log.

## type `host::HttpRequest`

`src/lib.rs`

```rust
pub type HttpRequest = super::super::super::enco::plugin::types::HttpRequest;
```

## type `host::HttpResponse`

`src/lib.rs`

```rust
pub type HttpResponse = super::super::super::enco::plugin::types::HttpResponse;
```

## type `host::Json`

`src/lib.rs`

```rust
pub type Json = super::super::super::enco::plugin::types::Json;
```

# module `enco_sdk::types`

`src/lib.rs`

Canonical data exchanged between the host and plugins.

- struct `types::Datetime` — A UTC instant, shaped like `wasi:clocks/wall-clock.datetime`.
- enum `types::Effect` — Mutation semantics used to order calls and settle interrupted work.
- struct `types::Extension` — Opaque adapter fields: the whole message as the adapter that wrote it replays it.
- struct `types::Failure` — An operation failure.
- struct `types::HttpRequest` — What the host sends over HTTP: the method, destination, headers, body and time limits.
- struct `types::HttpResponse` — An HTTP response, whatever its status, with its whole body.
- struct `types::Image` — An image in a message.
- enum `types::ImageFormat` — Image encodings that every supported service accepts.
- struct `types::Message` — A canonical message sent to or returned by the model.
- enum `types::Outcome` — A known result, a known failure, or an external effect that cannot be confirmed.
- struct `types::Overflow` — The service turned a request away as larger than the model accepts.
- enum `types::Part` — Ordered text, images, tool interactions and opaque extensions within a message.
- enum `types::QuoteKind` — How a message relates to messages it quotes.
- enum `types::Role` — Identifies the speaker of a canonical model message.
- enum `types::RunEnd` — How a Run ended.
- struct `types::Settings` — The model and adapter options of the endpoint this call is for.
- struct `types::ToolCall` — A proposed tool invocation.
- struct `types::ToolResult` — A tool settlement.
- struct `types::ToolSpec` — A tool disclosed to the model.
- struct `types::Unviewable` — Part of a message's content kept only as a description, such as a location or an attachment that could not be fetched.
- enum `types::UnviewableReason` — Why part of a message is kept only as a description.
- struct `types::Usage` — Token counts reported by the service, including cache hits when available.
- type `types::Json` — A JSON document encoded as UTF-8 text.

## struct `types::Datetime`

`src/lib.rs`

```rust
pub struct Datetime {
    pub seconds: u64,
    pub nanoseconds: u32,
}
```

A UTC instant, shaped like `wasi:clocks/wall-clock.datetime`.

- `seconds` — Seconds since the Unix epoch.
- `nanoseconds` — Nanoseconds past `seconds`.

Implements:

```rust
impl Clone for Datetime
impl Copy for Datetime
impl Debug for Datetime
impl PartialEq for Datetime
```

## enum `types::Effect`

`src/lib.rs`

```rust
pub enum Effect {
    ReadOnly,
    Idempotent,
    SideEffect,
}
```

Mutation semantics used to order calls and settle interrupted work.

Consecutive read-only calls run together; other calls run one at a time. A call cut off by
a crash fails as retryable when it is read-only, and settles as unknown otherwise.

- `ReadOnly` — Changes nothing beyond its result.
- `Idempotent` — Making the call again has the same effect as making it once.
- `SideEffect` — Changes something that must not be changed again blindly.

Implements:

```rust
impl Clone for Effect
impl Copy for Effect
impl Debug for Effect
impl Eq for Effect
impl Ord for Effect
impl PartialEq for Effect
impl PartialOrd for Effect
```

## struct `types::Extension`

`src/lib.rs`

```rust
pub struct Extension {
    pub data: Json,
}
```

Opaque adapter fields: the whole message as the adapter that wrote it replays it.

The message's other parts are derived from them, so a message has at most one, and its
JSON text is no shorter than their text plus each tool call's name and arguments. The host
replays them only to their originating plugin identity.

- `data` — The fields, as the adapter that wrote them expects them back.

Implements:

```rust
impl Clone for Extension
impl Debug for Extension
impl PartialEq for Extension
```

## struct `types::Failure`

`src/lib.rs`

```rust
pub struct Failure {
    pub code: String,
    pub message: String,
    pub retryable: bool,
}
```

An operation failure.

- `code` — A stable classification, such as `timeout` or `provider.auth`.
- `message` — What went wrong, for the Agent and the owner to read.
- `retryable` — Whether the same request may succeed later.

Implements:

```rust
impl Clone for Failure
impl Debug for Failure
impl Display for Failure
impl Error for Failure
impl PartialEq for Failure
```

## struct `types::HttpRequest`

`src/lib.rs`

```rust
pub struct HttpRequest {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: ::core::option::Option<Vec<u8>>,
    pub timeout_ms: ::core::option::Option<u32>,
    pub idle_timeout_ms: ::core::option::Option<u32>,
}
```

What the host sends over HTTP: the method, destination, headers, body and time limits.

For `host.http`, `url` is an absolute URL. A mapper's request goes to the service it maps:
`url` is a path starting with `/`, which the host joins to that service's base URL. A
channel's may also be an absolute URL on the base URL's origin or on one of its `origins`.

Without a `user-agent` header, the host sends `Enco/<version>`. Running out of either time
limit is a timeout.

- `method` — The method, such as `GET` or `POST`.
- `url` — Where to send it, as stated above.
- `headers` — Header names and values, in order.
- `body` — The bytes to send, if any.
- `timeout_ms` — The limit in milliseconds on the whole exchange, from sending to the end of the body;
  the host's default when absent.
- `idle_timeout_ms` — The longest wait in milliseconds for anything from the service, so a silent one fails.

  It bounds the wait for the response head after sending, then for each next bytes of
  the body. Absent, only `timeout-ms` applies.

Implements:

```rust
impl Clone for HttpRequest
impl Debug for HttpRequest
impl PartialEq for HttpRequest
```

## struct `types::HttpResponse`

`src/lib.rs`

```rust
pub struct HttpResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}
```

An HTTP response, whatever its status, with its whole body.

- `status` — The status code, such as 200.
- `headers` — Header names and values, in order.
- `body` — The whole body.

Implements:

```rust
impl Clone for HttpResponse
impl Debug for HttpResponse
impl PartialEq for HttpResponse
```

## struct `types::Image`

`src/lib.rs`

```rust
pub struct Image {
    pub format: ImageFormat,
    pub data: Vec<u8>,
}
```

An image in a message.

- `format` — How `data` is encoded.
- `data` — The image bytes as stored, not base64.

### `types::Image::base64`

```rust
pub fn base64(&self) -> String
```

The image bytes as standard Base64 with padding, as data URLs and inline JSON images expect.

Implements:

```rust
impl Clone for Image
impl Debug for Image
impl PartialEq for Image
```

## enum `types::ImageFormat`

`src/lib.rs`

```rust
pub enum ImageFormat {
    Png,
    Jpeg,
    Webp,
}
```

Image encodings that every supported service accepts.

### `types::ImageFormat::mime`

```rust
pub fn mime(self) -> &'static str
```

The MIME type of this format, such as `image/png`.

Implements:

```rust
impl Clone for ImageFormat
impl Copy for ImageFormat
impl Debug for ImageFormat
impl Eq for ImageFormat
impl Ord for ImageFormat
impl PartialEq for ImageFormat
impl PartialOrd for ImageFormat
```

## struct `types::Message`

`src/lib.rs`

```rust
pub struct Message {
    pub role: Role,
    pub parts: Vec<Part>,
}
```

A canonical message sent to or returned by the model.

- `role` — Who speaks.
- `parts` — The content, in order.

Implements:

```rust
impl Clone for Message
impl Debug for Message
impl PartialEq for Message
```

## enum `types::Outcome`

`src/lib.rs`

```rust
pub enum Outcome {
    Ok(Json),
    Failed(Failure),
    Unknown(Failure),
}
```

A known result, a known failure, or an external effect that cannot be confirmed.

- `Ok` — The call succeeded with this JSON result.
- `Failed` — The call failed, and its effects are known.
- `Unknown` — An external effect may have happened and cannot be confirmed; it is never retried
  automatically.

Implements:

```rust
impl Clone for Outcome
impl Debug for Outcome
impl PartialEq for Outcome
```

## struct `types::Overflow`

`src/lib.rs`

```rust
pub struct Overflow {
    pub counted: ::core::option::Option<u64>,
    pub accepted: ::core::option::Option<u64>,
    pub message: String,
}
```

The service turned a request away as larger than the model accepts.

- `counted` — The request's input as the service counted it, when it says; above `accepted` when
  both are present.
- `accepted` — The most input the service accepts for this request, when it says, after any output
  it counts against the same window.
- `message` — What the service said, for the Agent and the owner to read.

Implements:

```rust
impl Clone for Overflow
impl Debug for Overflow
impl PartialEq for Overflow
```

## enum `types::Part`

`src/lib.rs`

```rust
pub enum Part {
    Text(String),
    ToolCall(ToolCall),
    ToolResult(ToolResult),
    Extension(Extension),
    Image(Image),
}
```

Ordered text, images, tool interactions and opaque extensions within a message.

- `Text` — Text the speaker wrote.
- `ToolCall` — A tool call the assistant proposes.
- `ToolResult` — The result of a tool call.
- `Extension` — Adapter fields kept for the plugin that wrote them.
- `Image` — An image attached to the message.

Implements:

```rust
impl Clone for Part
impl Debug for Part
impl PartialEq for Part
```

## enum `types::QuoteKind`

`src/lib.rs`

```rust
pub enum QuoteKind {
    Reply,
    Forward,
}
```

How a message relates to messages it quotes.

- `Reply` — It answers the message, or the messages that message forwarded.
- `Forward` — It passes the messages on from elsewhere.

Implements:

```rust
impl Clone for QuoteKind
impl Copy for QuoteKind
impl Debug for QuoteKind
impl Eq for QuoteKind
impl Ord for QuoteKind
impl PartialEq for QuoteKind
impl PartialOrd for QuoteKind
```

## enum `types::Role`

`src/lib.rs`

```rust
pub enum Role {
    System,
    User,
    Assistant,
    Tool,
}
```

Identifies the speaker of a canonical model message.

Implements:

```rust
impl Clone for Role
impl Copy for Role
impl Debug for Role
impl Eq for Role
impl Ord for Role
impl PartialEq for Role
impl PartialOrd for Role
```

## enum `types::RunEnd`

`src/lib.rs`

```rust
pub enum RunEnd {
    Completed,
    BudgetExhausted,
    Interrupted,
    Cancelled,
    Backtracked,
    Failed(Failure),
    Halted,
}
```

How a Run ended.

- `Completed` — It finished.
- `BudgetExhausted` — It used every Round it was allowed.
- `Interrupted` — It was cut off: Enco restarted, or the Session was taken over by another node.
- `Cancelled` — It was cancelled.
- `Backtracked` — The owner went back in the conversation, which stopped it.
- `Failed` — Execution stopped with this recorded failure.
- `Halted` — A halt of this Session or an ancestor stopped it.

Implements:

```rust
impl Clone for RunEnd
impl Debug for RunEnd
impl PartialEq for RunEnd
```

## struct `types::Settings`

`src/lib.rs`

```rust
pub struct Settings {
    pub model: String,
    pub options: Json,
}
```

The model and adapter options of the endpoint this call is for.

The endpoint's base URL stays with the host, which joins a mapper's request path to it.

- `model` — The model the service runs.
- `options` — Options the adapter merges into its request, as a JSON object.

Implements:

```rust
impl Clone for Settings
impl Debug for Settings
impl PartialEq for Settings
```

## struct `types::ToolCall`

`src/lib.rs`

```rust
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: String,
}
```

A proposed tool invocation.

- `id` — The call ID the service assigned, or empty when it assigns none.
- `name` — The tool to call, by the name its `tool-spec` declares.
- `arguments` — The arguments as the model wrote them, as JSON text.

Implements:

```rust
impl Clone for ToolCall
impl Debug for ToolCall
impl PartialEq for ToolCall
```

## struct `types::ToolResult`

`src/lib.rs`

```rust
pub struct ToolResult {
    pub call_id: String,
    pub content: String,
    pub is_error: bool,
}
```

A tool settlement.

- `call_id` — The `id` of the `tool-call` this result answers.
- `content` — The result text the model reads.
- `is_error` — Whether the call failed.

Implements:

```rust
impl Clone for ToolResult
impl Debug for ToolResult
impl PartialEq for ToolResult
```

## struct `types::ToolSpec`

`src/lib.rs`

```rust
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub input_schema: Json,
    pub effect: Effect,
}
```

A tool disclosed to the model.

`input-schema` describes the argument object in a subset of JSON Schema:
- objects with `properties` and `required`, always with `additionalProperties: false`;
- strings with `enum`, `minLength` and `maxLength`;
- integers and numbers with `minimum` and `maximum`;
- booleans;
- arrays with `items`, `minItems` and `maxItems`;
- `anyOf` with two or more schemas.

Any schema below the root may carry a `description` and a `default` that fits it; the root
is an object and carries neither. A declaration outside the subset fails to load. The host
checks every call against the schema before the plugin sees it: an optional property given
as null counts as not given, and an integer written with a zero fraction, such as 5.0,
arrives as 5.

- `name` — The name the model calls the tool by: ASCII letters, digits, underscores or hyphens,
  unique among the plugin's tools.
- `description` — What the tool does, for the model to read.
- `input_schema` — The argument object, in the subset of JSON Schema stated above.

  Put first in `required` the argument that says what a call is about, such as a path: it
  is the one the owner sees while the call runs.
- `effect` — What a call may change; completion adapters ignore it, and the host uses it when
  dispatching.

Implements:

```rust
impl Clone for ToolSpec
impl Debug for ToolSpec
impl PartialEq for ToolSpec
```

## struct `types::Unviewable`

`src/lib.rs`

```rust
pub struct Unviewable {
    pub what: String,
    pub reason: UnviewableReason,
}
```

Part of a message's content kept only as a description, such as a location or an
attachment that could not be fetched.

Facts about the message, such as who sent it, are not content: one that cannot be read is
absent instead.

- `what` — A plain description such as report.pdf, voice message or location, not a protocol type
  name.
- `reason` — Why it cannot be shown.

### `types::Unviewable::unavailable`

`src/channel.rs`

```rust
pub fn unavailable(what: impl Into<String>, reason: impl Into<String>) -> Self
```

`what`, which could not be retrieved for `reason`.

Implements:

```rust
impl Clone for Unviewable
impl Debug for Unviewable
impl PartialEq for Unviewable
```

## enum `types::UnviewableReason`

`src/lib.rs`

```rust
pub enum UnviewableReason {
    Unsupported,
    Unavailable(String),
}
```

Why part of a message is kept only as a description.

- `Unsupported` — It is not a file Enco can keep, such as a location or a poll.
- `Unavailable` — It could not be retrieved, for this reason.

Implements:

```rust
impl Clone for UnviewableReason
impl Debug for UnviewableReason
impl PartialEq for UnviewableReason
```

## struct `types::Usage`

`src/lib.rs`

```rust
pub struct Usage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cached_input_tokens: ::core::option::Option<u64>,
}
```

Token counts reported by the service, including cache hits when available.

- `input_tokens` — Tokens the request used.
- `output_tokens` — Tokens the reply used.
- `cached_input_tokens` — The part of `input-tokens` served from the service's cache, when it reports one.

Implements:

```rust
impl Clone for Usage
impl Copy for Usage
impl Debug for Usage
impl PartialEq for Usage
```

## type `types::Json`

`src/lib.rs`

```rust
pub type Json = String;
```

A JSON document encoded as UTF-8 text.

# module `enco_sdk::bindings::enco`

`src/lib.rs`

- module `bindings::enco::plugin` — (no summary)

# module `enco_sdk::bindings::exports`

`src/lib.rs`

- module `bindings::exports::enco` — (no summary)

# module `enco_sdk::protocol::chat`

`src/protocol/chat.rs`

OpenAI-compatible Chat Completions and embeddings, as the pure encode and decode a Provider
exports.

- fn `protocol::chat::decode` — What a Chat Completions response means, streamed or not.
- fn `protocol::chat::decode_embedding` — One vector per input, in input order, from an `embeddings` response to `count` inputs.
- fn `protocol::chat::encode` — The request for one Chat Completions call, streamed with its usage unless the options set `stream` to `false`.
- fn `protocol::chat::encode_embedding` — The request that embeds each input through the `embeddings` endpoint.

## fn `protocol::chat::decode`

`src/protocol/chat.rs`

```rust
pub fn decode(response: &super::HttpResponse) -> Result<super::Completion, super::CompleteError>
```

What a Chat Completions response means, streamed or not.

A stream folds into the response it is in one piece (see `chunks::fold`). A reply with fields
the contract has no place for is kept whole in an extension part and sent back as it came. A
refusal that states the model's maximum context length, as DeepSeek's does, is an overflow.
A service that streams no usage fails with `missing usage`; the owner can then turn streaming
off.

## fn `protocol::chat::decode_embedding`

`src/protocol/chat.rs`

```rust
pub fn decode_embedding(count: u32, response: &super::HttpResponse) -> Result<Vec<Vec<f32>>, crate::types::Failure>
```

One vector per input, in input order, from an `embeddings` response to `count` inputs.

The indexes must cover the vectors once, and the vectors must be the embeddings
`embeddings` accepts; otherwise the response is `provider.bad_response`.

## fn `protocol::chat::encode`

`src/protocol/chat.rs`

```rust
pub fn encode(settings: &super::Settings, request: super::Request) -> Result<super::HttpRequest, crate::types::Failure>
```

The request for one Chat Completions call, streamed with its usage unless the options set
`stream` to `false`.

`settings.options` may add fields to the request, but not replace one this function writes or
reserves, such as `model`, `messages` or `stream_options`.

## fn `protocol::chat::encode_embedding`

`src/protocol/chat.rs`

```rust
pub fn encode_embedding(settings: &super::Settings, inputs: &[String]) -> Result<super::HttpRequest, crate::types::Failure>
```

The request that embeds each input through the `embeddings` endpoint.

It times out after 30 seconds. `settings.options` may add fields, but not replace `model`,
`input` or `encoding_format`.

# module `enco_sdk::protocol::stream`

`src/protocol/stream.rs`

Streamed completions: the request that asks for a stream, the server-sent events it brings
back, and the failures a stream reports on the way.

A stream is only transport. The host reads it whole, and the mapper folds its events into the
JSON the same reply has as one response, so one reading follows either way (see [`answer`]).

[`answer`]: super::answer

- struct `protocol::stream::Event` — One server-sent event: its type, `message` when the stream named none, and its data.
- fn `protocol::stream::ended_early` — A stream that ended before `marker`, its protocol's sign of a complete reply.
- fn `protocol::stream::events` — The events of an SSE body, read by the WHATWG rules.
- fn `protocol::stream::post_completion` — A completion POST of `body` as JSON to `url`, a path the host joins to the endpoint.
- fn `protocol::stream::status_failure` — The failure an HTTP `status` means, with `message`.
- fn `protocol::stream::streaming` — Whether the caller's options ask for a stream, and the options without `stream`.
- const `protocol::stream::STREAM_IDLE_TIMEOUT_MS` — How long a streamed completion may go without a byte, in milliseconds.
- const `protocol::stream::STREAM_TIMEOUT_MS` — How long a streamed completion may take in all, in milliseconds.

## struct `protocol::stream::Event`

`src/protocol/stream.rs`

```rust
pub struct Event {
    pub name: String,
    pub data: String,
}
```

One server-sent event: its type, `message` when the stream named none, and its data.

- `name` — The `event` field, or `message`.
- `data` — The `data` lines joined with `\n`.

Implements:

```rust
impl Clone for Event
impl Debug for Event
impl Eq for Event
impl PartialEq for Event
```

## fn `protocol::stream::ended_early`

`src/protocol/stream.rs`

```rust
pub fn ended_early(marker: &str) -> types::Failure
```

A stream that ended before `marker`, its protocol's sign of a complete reply.

The service cut the reply short, so asking again may succeed: a retryable `provider.server`.

## fn `protocol::stream::events`

`src/protocol/stream.rs`

```rust
pub fn events(body: &[u8]) -> Result<Vec<Event>, types::Failure>
```

The events of an SSE body, read by the WHATWG rules.

Lines end in CRLF, LF or CR; a leading BOM is skipped; a line starting with `:` is a comment;
one space after a field's colon is dropped; `data` lines join with `\n`; a blank line
dispatches an event that has data. What follows the last line ending is unfinished and is
dropped, as is an event the body ends without dispatching. A body that is not UTF-8 is
`provider.bad_response`.

## fn `protocol::stream::post_completion`

`src/protocol/stream.rs`

```rust
pub fn post_completion(url: impl Into<String>, body: &serde_json::Value, stream: bool) -> super::HttpRequest
```

A completion POST of `body` as JSON to `url`, a path the host joins to the endpoint.

A stream asks for `text/event-stream` and may take `STREAM_TIMEOUT_MS` in all, with at most
`STREAM_IDLE_TIMEOUT_MS` between bytes; a single reply may take `COMPLETION_TIMEOUT_MS`.

## fn `protocol::stream::status_failure`

`src/protocol/stream.rs`

```rust
pub fn status_failure(status: u16, message: impl Into<String>) -> types::Failure
```

The failure an HTTP `status` means, with `message`.

Retryable: 408 (`timeout`), 429 (`provider.rate_limited`) and 5xx (`provider.server`). Not
retryable: 401 and 403 (`provider.auth`) and any other status (`provider.bad_request`). A
stream that reports an error after its 200 is classified here by the status its protocol
gives that error.

## fn `protocol::stream::streaming`

`src/protocol/stream.rs`

```rust
pub fn streaming(options: &str) -> Result<(bool, String), types::Failure>
```

Whether the caller's options ask for a stream, and the options without `stream`.

`stream` is Enco's own option, not a field of the request: `true` unless the owner wrote
`false`; anything else is `provider.bad_request`.

## const `protocol::stream::STREAM_IDLE_TIMEOUT_MS`

`src/protocol/stream.rs`

```rust
pub const STREAM_IDLE_TIMEOUT_MS: u32 = 300_000;
```

How long a streamed completion may go without a byte, in milliseconds.

Five minutes, as in codex and rig: a reasoning model that streams no summary can be silent for
minutes. A gateway's keepalive comments count as bytes.

## const `protocol::stream::STREAM_TIMEOUT_MS`

`src/protocol/stream.rs`

```rust
pub const STREAM_TIMEOUT_MS: u32 = 1_800_000;
```

How long a streamed completion may take in all, in milliseconds.

Thirty minutes: while bytes keep coming the reply is progressing, and 32k tokens at 20 a
second take 27 minutes.

# module `enco_sdk::bindings::enco::plugin`

`src/lib.rs`

- module `bindings::enco::plugin::host` — same as `host`
- module `bindings::enco::plugin::types` — same as `types`

# module `enco_sdk::bindings::exports::enco`

`src/lib.rs`

- module `bindings::exports::enco::plugin` — (no summary)

# module `enco_sdk::bindings::exports::enco::plugin`

`src/lib.rs`

- module `bindings::exports::enco::plugin::channel` — Translates a messaging protocol as a pure state machine; the host owns connections, timers and credentials.
- module `bindings::exports::enco::plugin::completion` — Adapts canonical requests to a model service protocol, as a pure mapper.
- module `bindings::exports::enco::plugin::lifecycle` — Describes and checks the component without assigning its registry identity.

# module `enco_sdk::bindings::exports::enco::plugin::channel`

`src/lib.rs`

Translates a messaging protocol as a pure state machine; the host owns connections, timers and
credentials.

The host records each external input before handing it over, and carries out what the mapper
asks.

- enum `bindings::exports::enco::plugin::channel::Action` — same as `channel::Action`
- struct `bindings::exports::enco::plugin::channel::ActivityEpilogue` — same as `channel::ActivityEpilogue`
- enum `bindings::exports::enco::plugin::channel::ActivityUpdate` — same as `channel::ActivityUpdate`
- struct `bindings::exports::enco::plugin::channel::ActivityView` — same as `channel::ActivityView`
- enum `bindings::exports::enco::plugin::channel::Arrival` — Something that reached the mapper through the host.
- struct `bindings::exports::enco::plugin::channel::Attachment` — same as `channel::Attachment`
- struct `bindings::exports::enco::plugin::channel::Closure` — How a socket ended.
- struct `bindings::exports::enco::plugin::channel::Command` — A command the host understands, as it should appear in the protocol's menus.
- enum `bindings::exports::enco::plugin::channel::CommandKind` — same as `channel::CommandKind`
- struct `bindings::exports::enco::plugin::channel::Content` — same as `channel::Content`
- enum `bindings::exports::enco::plugin::channel::ConversationName` — same as `channel::ConversationName`
- struct `bindings::exports::enco::plugin::channel::Fault` — What a protocol answer means for the host's settlement and retries.
- enum `bindings::exports::enco::plugin::channel::FetchStep` — The next step of fetching the content a locator names.
- struct `bindings::exports::enco::plugin::channel::FileData` — File bytes for one outgoing message.
- struct `bindings::exports::enco::plugin::channel::Identity` — The account a connection reaches.
- struct `bindings::exports::enco::plugin::channel::Inbound` — A message that arrived, as the protocol describes it.
- struct `bindings::exports::enco::plugin::channel::Outgoing` — Markdown text with at most one file to send.
- struct `bindings::exports::enco::plugin::channel::PacingGap` — The time the host leaves before each message it sends through one connection.
- struct `bindings::exports::enco::plugin::channel::Quote` — same as `channel::Quote`
- enum `bindings::exports::enco::plugin::channel::Quoted` — same as `channel::Quoted`
- struct `bindings::exports::enco::plugin::channel::QuotedMessage` — same as `channel::QuotedMessage`
- enum `bindings::exports::enco::plugin::channel::ReadStep` — How the host reads the protocol next.
- struct `bindings::exports::enco::plugin::channel::Reading` — What the mapper asks of the host after one arrival.
- struct `bindings::exports::enco::plugin::channel::Socket` — A WebSocket the host opens and keeps until the mapper asks to reconnect or the connection stops; its opening request carries the `user-agent` `Enco/<version>`.
- struct `bindings::exports::enco::plugin::channel::ToolActivity` — same as `channel::ToolActivity`
- enum `bindings::exports::enco::plugin::channel::ToolState` — same as `channel::ToolState`
- trait `bindings::exports::enco::plugin::channel::Guest` — (no summary)
- type `bindings::exports::enco::plugin::channel::Datetime` — (no summary)
- type `bindings::exports::enco::plugin::channel::Failure` — (no summary)
- type `bindings::exports::enco::plugin::channel::HttpRequest` — (no summary)
- type `bindings::exports::enco::plugin::channel::HttpResponse` — (no summary)
- type `bindings::exports::enco::plugin::channel::Json` — (no summary)
- type `bindings::exports::enco::plugin::channel::QuoteKind` — (no summary)
- type `bindings::exports::enco::plugin::channel::RunEnd` — (no summary)
- type `bindings::exports::enco::plugin::channel::Unviewable` — (no summary)

## enum `bindings::exports::enco::plugin::channel::Arrival`

`src/lib.rs`

```rust
pub enum Arrival {
    Response(HttpResponse),
    Frame(String),
    Closed(Closure),
    Timer,
}
```

Something that reached the mapper through the host.

- `Response` — The response to the read request.
- `Frame` — A text frame on the open socket.
- `Closed` — The socket closed, by the protocol or through a network failure.
- `Timer` — The timer the mapper set has expired; its reading can change state and request actions,
  but has no inbound messages.

Implements:

```rust
impl Clone for Arrival
impl Debug for Arrival
impl PartialEq for Arrival
```

## struct `bindings::exports::enco::plugin::channel::Closure`

`src/lib.rs`

```rust
pub struct Closure {
    pub code: ::core::option::Option<u16>,
    pub reason: String,
}
```

How a socket ended.

- `code` — The close code, when the protocol sent one.
- `reason` — The close reason, or the host's description of the network failure.

Implements:

```rust
impl Clone for Closure
impl Debug for Closure
impl PartialEq for Closure
```

## struct `bindings::exports::enco::plugin::channel::Command`

`src/lib.rs`

```rust
pub struct Command {
    pub kind: CommandKind,
    pub description: String,
    pub direct: bool,
    pub group: bool,
}
```

A command the host understands, as it should appear in the protocol's menus.

- `kind` — Which command.
- `description` — What it does, for the menu.
- `direct` — Whether it applies in private conversations: one-to-one ones, and those in a realm the
  owner declared private.
- `group` — Whether it applies in group conversations that are not private.

Implements:

```rust
impl Clone for Command
impl Debug for Command
impl PartialEq for Command
```

## struct `bindings::exports::enco::plugin::channel::Fault`

`src/lib.rs`

```rust
pub struct Fault {
    pub failure: Failure,
    pub unknown: bool,
    pub fatal: bool,
    pub retry_after: ::core::option::Option<u32>,
}
```

What a protocol answer means for the host's settlement and retries.

- `failure` — What failed.
- `unknown` — The request may have taken effect, so it must not be sent again.
- `fatal` — The whole connection is unusable, not just this request or destination.
- `retry_after` — How long the protocol asks to wait before retrying, in seconds.

Implements:

```rust
impl Clone for Fault
impl Debug for Fault
impl Display for Fault
impl Error for Fault
impl PartialEq for Fault
```

## enum `bindings::exports::enco::plugin::channel::FetchStep`

`src/lib.rs`

```rust
pub enum FetchStep {
    Request(HttpRequest),
    Download(String),
    File(Vec<u8>),
    Messages(Vec<QuotedMessage>),
    Name(String),
    Unavailable(String),
}
```

The next step of fetching the content a locator names.

- `Request` — Send this request and call again with its response.
- `Download` — Get this absolute URL taken from the protocol's content and call again with its
  response.

  The host sends it without credentials and only to one of the mapper's `origins`, so
  content never chooses a path on the service; an address elsewhere makes the attachment
  unavailable.
- `File` — The bytes of the file an attachment's locator names.
- `Messages` — The messages a quote's locator names, listed as `quoted.messages` is.
- `Name` — The nonempty name a `conversation-name` locator names.
- `Unavailable` — The protocol refused it for good; the text says why.

Implements:

```rust
impl Clone for FetchStep
impl Debug for FetchStep
impl PartialEq for FetchStep
```

## struct `bindings::exports::enco::plugin::channel::FileData`

`src/lib.rs`

```rust
pub struct FileData {
    pub name: String,
    pub data: Vec<u8>,
}
```

File bytes for one outgoing message.

- `name` — The filename without its original directory.
- `data` — The original bytes, encoded by the mapper for transport.

Implements:

```rust
impl Clone for FileData
impl Debug for FileData
impl PartialEq for FileData
```

## struct `bindings::exports::enco::plugin::channel::Identity`

`src/lib.rs`

```rust
pub struct Identity {
    pub protocol: String,
    pub account: String,
    pub facts: Json,
}
```

The account a connection reaches.

- `protocol` — A nonempty protocol name without colons; with `account`, it keys connection state.
- `account` — A nonempty, stable account ID within the protocol, treated as opaque by the host.
- `facts` — What the mapper needs to know about the account later, such as the bot's username.

Implements:

```rust
impl Clone for Identity
impl Debug for Identity
impl PartialEq for Identity
```

## struct `bindings::exports::enco::plugin::channel::Inbound`

`src/lib.rs`

```rust
pub struct Inbound {
    pub key: String,
    pub conversation: String,
    pub realm: ::core::option::Option<String>,
    pub conversation_name: ::core::option::Option<ConversationName>,
    pub message: String,
    pub sender: ::core::option::Option<String>,
    pub sender_name: ::core::option::Option<String>,
    pub direct: bool,
    pub addressed: bool,
    pub reply_to: ::core::option::Option<String>,
    pub respond: ::core::option::Option<String>,
    pub action: Action,
}
```

A message that arrived, as the protocol describes it.

- `key` — The protocol's key for accepting this message once, such as an update or event ID.
- `conversation` — The conversation, where replies go.
- `realm` — The realm this conversation is in, such as a Discord server or a Telegram chat with
  topics; absent for a conversation on its own.

  A realm is what a protocol groups several conversations under; a direct chat or a group
  without topics is in none. Its ID is nonempty. The owner can declare a realm private to
  them; its conversations are then private.
- `conversation_name` — The conversation's name, such as a topic's title, when the protocol gives one; the host
  only uses it to name a Session made for the conversation.
- `message` — This message's ID, unique within the conversation.
- `sender` — The sender's ID, when the protocol reports one.
- `sender_name` — The sender's display name, when the protocol reports one.
- `direct` — Whether the conversation is one to one.
- `addressed` — Whether the message is addressed to this bot; always true in a direct conversation.
- `reply_to` — The message this one replies to, or the message a command was invoked on.
- `respond` — The handle for answering this message once accepted, when the protocol expects an
  answer, such as for a command or a button.
- `action` — What it asks for.

Implements:

```rust
impl Clone for Inbound
impl Debug for Inbound
impl PartialEq for Inbound
```

## struct `bindings::exports::enco::plugin::channel::Outgoing`

`src/lib.rs`

```rust
pub struct Outgoing {
    pub text: String,
    pub file: ::core::option::Option<FileData>,
}
```

Markdown text with at most one file to send.

- `text` — All text to send, in Markdown.
- `file` — A file to send with this text, if any.

Implements:

```rust
impl Clone for Outgoing
impl Debug for Outgoing
impl PartialEq for Outgoing
```

## struct `bindings::exports::enco::plugin::channel::PacingGap`

`src/lib.rs`

```rust
pub struct PacingGap {
    pub minimum_ms: u32,
    pub jitter_ms: u32,
}
```

The time the host leaves before each message it sends through one connection.

Each field is at most the limit the manual lists for channel `pacing`; a larger gap fails
loading, because stopping a connection waits out a started gap.

- `minimum_ms` — The least milliseconds from one message finishing to the next one starting.
- `jitter_ms` — Up to this many more milliseconds before each message, chosen at random.

Implements:

```rust
impl Clone for PacingGap
impl Copy for PacingGap
impl Debug for PacingGap
impl PartialEq for PacingGap
```

## enum `bindings::exports::enco::plugin::channel::ReadStep`

`src/lib.rs`

```rust
pub enum ReadStep {
    Request(HttpRequest),
    Socket(Socket),
}
```

How the host reads the protocol next.

- `Request` — Send this request; its response is one arrival.
- `Socket` — Open this socket; each frame on it is one arrival, until it closes.

Implements:

```rust
impl Clone for ReadStep
impl Debug for ReadStep
impl PartialEq for ReadStep
```

## struct `bindings::exports::enco::plugin::channel::Reading`

`src/lib.rs`

```rust
pub struct Reading {
    pub messages: Vec<Inbound>,
    pub state: ::core::option::Option<Json>,
    pub frames: Vec<String>,
    pub acknowledgments: Vec<HttpRequest>,
    pub timer: ::core::option::Option<u32>,
    pub reconnect: bool,
}
```

What the mapper asks of the host after one arrival.

- `messages` — Messages to accept, in order.
- `state` — The protocol state after this arrival; absent leaves it unchanged.

  The host uses it for the next call at once, and commits it once every message of this
  reading is accepted.
- `frames` — Text frames to send on the socket now, in order.
- `acknowledgments` — Protocol acknowledgments to send before acceptance, with no effect beyond confirming
  receipt.

  Answers to this reading's messages are sent only after these complete.
- `timer` — Milliseconds until a `timer` arrival, replacing any pending timer; absent keeps it.
  Timers end with the socket.
- `reconnect` — Close the socket and start the next read with `read`.

Implements:

```rust
impl Clone for Reading
impl Debug for Reading
impl PartialEq for Reading
```

## struct `bindings::exports::enco::plugin::channel::Socket`

`src/lib.rs`

```rust
pub struct Socket {
    pub url: String,
    pub close_code: u16,
}
```

A WebSocket the host opens and keeps until the mapper asks to reconnect or the connection
stops; its opening request carries the `user-agent` `Enco/<version>`.

- `url` — Where to open the socket: a path on the base URL, or an absolute `ws` or `wss` URL.

  A path starts with `/` and joins the base URL with `http` turned into `ws` and `https`
  into `wss`. An absolute URL must be on the base URL's host and port, or at one of the
  mapper's `origins`.
- `close_code` — The code the host closes the socket with; a protocol that resumes sessions across
  reconnects may need one other than 1000.

Implements:

```rust
impl Clone for Socket
impl Debug for Socket
impl PartialEq for Socket
```

## trait `bindings::exports::enco::plugin::channel::Guest`

`src/lib.rs`

```rust
pub trait Guest
```

### `bindings::exports::enco::plugin::channel::Guest::origins`

```rust
fn origins() -> Vec<String>
```

Additional origins for requests and sockets; `*.` before a host covers its subdomains. Read
when the code loads.

### `bindings::exports::enco::plugin::channel::Guest::pacing`

```rust
fn pacing() -> ::core::option::Option<PacingGap>
```

The gap before each message `send` builds; absent sends each as soon as it is ready. Read
when the code loads.

### `bindings::exports::enco::plugin::channel::Guest::identify`

```rust
fn identify() -> HttpRequest
```

The request that reads which account the connection reaches.

### `bindings::exports::enco::plugin::channel::Guest::identified`

```rust
fn identified(response: HttpResponse) -> ::core::result::Result<Identity, Fault>
```

The account in that request's response.

### `bindings::exports::enco::plugin::channel::Guest::read`

```rust
fn read(identity: Identity, state: ::core::option::Option<Json>) -> ::core::result::Result<ReadStep, Fault>
```

How to read next, from the latest protocol state; `state` is absent before the protocol
gave one.

`channel.invalid_state` means the state cannot be resumed. The host clears only that
state and retries from `none`, keeping routes and other committed business facts. If the
mapper rejects `none` too, the host stops the connection.

### `bindings::exports::enco::plugin::channel::Guest::received`

```rust
fn received(identity: Identity, state: ::core::option::Option<Json>, arrival: Arrival) -> ::core::result::Result<Reading, Fault>
```

What an arrival means, given the latest protocol state.

### `bindings::exports::enco::plugin::channel::Guest::fetch`

```rust
fn fetch(locator: String, responses: Vec<HttpResponse>, limit: u32) -> ::core::result::Result<FetchStep, Fault>
```

The next step of fetching the content at `locator`, given the responses so far.

One fetch may send at most `limit` requests and downloads in all; asking for more is a
contract failure.

### `bindings::exports::enco::plugin::channel::Guest::split`

```rust
fn split(message: Outgoing) -> Vec<Outgoing>
```

The protocol messages to send, in order; at least one, none empty. Together they carry all
of the message's text and its file, laid out as the protocol needs.

### `bindings::exports::enco::plugin::channel::Guest::send`

```rust
fn send(conversation: String, part: Outgoing) -> ::core::result::Result<HttpRequest, Fault>
```

The request that sends one part to a conversation.

### `bindings::exports::enco::plugin::channel::Guest::answered`

```rust
fn answered(response: HttpResponse) -> ::core::result::Result<::core::option::Option<String>, Fault>
```

What the protocol answered: the ID of the message a request created, if any, or why it
failed.

A failure with code `channel.conversation_gone` means the conversation no longer exists;
the host forgets its route.

### `bindings::exports::enco::plugin::channel::Guest::respond`

```rust
fn respond(handle: String, text: ::core::option::Option<String>) -> ::core::result::Result<::core::option::Option<HttpRequest>, Fault>
```

The request that answers the accepted message carrying `handle`, showing `text`, which is
Markdown, to its sender; absent when nothing more needs sending.

### `bindings::exports::enco::plugin::channel::Guest::commands`

```rust
fn commands(identity: Identity, commands: Vec<Command>) -> Vec<HttpRequest>
```

Requests that offer the host's commands in the protocol's menus, sent when a connection
starts.

### `bindings::exports::enco::plugin::channel::Guest::activity`

```rust
fn activity(conversation: String, shown: ::core::option::Option<String>, update: ActivityUpdate) -> ::core::option::Option<HttpRequest>
```

Creates, refreshes, rewrites or removes a Run's view; absent when nothing needs sending,
and for a new view when the protocol shows none.

A view is not a message for the reader's attention: where the protocol allows, create it
without a notification. It must leave the reader free to write in the conversation while it
shows, for that is how they add to the work.

The host reads each response with `answered`. When it creates a live view (`view` without
`shown`), it keeps the message ID `answered` gives as `shown`, and without one the Run
shows no view there; an epilogue ends the view, so its ID is not kept.

### `bindings::exports::enco::plugin::channel::Guest::presence`

```rust
fn presence(conversation: String) -> ::core::option::Option<HttpRequest>
```

A passing sign in `conversation` that the Agent is working, such as typing; absent when the
protocol has none, or only one that keeps the reader from writing.

The host sends it only where the Run's replies go, when the Run starts and at each refresh
until it ends, keeps nothing of it, and reads its response with `answered`.

### `bindings::exports::enco::plugin::channel::Guest::open_conversation`

```rust
fn open_conversation(beside: String, session: Vec<String>) -> ::core::option::Option<HttpRequest>
```

The request opening a child Session's own conversation beside `beside`, where its parent
shows; absent when the mapper knows the protocol cannot open one there.

Where the protocol refuses to open one there, `opened` gives that failure and the child is
not shown on this connection. `session` is the child's full name, segment by segment; lay
out the title so that it reads apart from the conversations people open. Opening may leave
the protocol's one-time notice.

### `bindings::exports::enco::plugin::channel::Guest::opened`

```rust
fn opened(beside: String, response: HttpResponse) -> ::core::result::Result<String, Fault>
```

The nonempty ID of the conversation that an `open-conversation` request made beside
`beside` created, or why it failed.

### `bindings::exports::enco::plugin::channel::Guest::close_conversation`

```rust
fn close_conversation(conversation: String) -> ::core::option::Option<HttpRequest>
```

The request that puts away a conversation opened for a child Session once that Session is
archived; absent when nothing needs sending.

For instance, this deletes a topic or archives a thread. The host reads its response with
`answered`.

## type `bindings::exports::enco::plugin::channel::Datetime`

`src/lib.rs`

```rust
pub type Datetime = super::super::super::super::enco::plugin::types::Datetime;
```

## type `bindings::exports::enco::plugin::channel::Failure`

`src/lib.rs`

```rust
pub type Failure = super::super::super::super::enco::plugin::types::Failure;
```

## type `bindings::exports::enco::plugin::channel::HttpRequest`

`src/lib.rs`

```rust
pub type HttpRequest = super::super::super::super::enco::plugin::types::HttpRequest;
```

## type `bindings::exports::enco::plugin::channel::HttpResponse`

`src/lib.rs`

```rust
pub type HttpResponse = super::super::super::super::enco::plugin::types::HttpResponse;
```

## type `bindings::exports::enco::plugin::channel::Json`

`src/lib.rs`

```rust
pub type Json = super::super::super::super::enco::plugin::types::Json;
```

## type `bindings::exports::enco::plugin::channel::QuoteKind`

`src/lib.rs`

```rust
pub type QuoteKind = super::super::super::super::enco::plugin::types::QuoteKind;
```

## type `bindings::exports::enco::plugin::channel::RunEnd`

`src/lib.rs`

```rust
pub type RunEnd = super::super::super::super::enco::plugin::types::RunEnd;
```

## type `bindings::exports::enco::plugin::channel::Unviewable`

`src/lib.rs`

```rust
pub type Unviewable = super::super::super::super::enco::plugin::types::Unviewable;
```

# module `enco_sdk::bindings::exports::enco::plugin::completion`

`src/lib.rs`

Adapts canonical requests to a model service protocol, as a pure mapper.

The host sends what `encode` returns to the endpoint and records the response before `decode`
reads it, so each settlement can be traced to what the service said.

- enum `bindings::exports::enco::plugin::completion::CompleteError` — same as `protocol::CompleteError`
- struct `bindings::exports::enco::plugin::completion::Completion` — same as `protocol::Completion`
- struct `bindings::exports::enco::plugin::completion::Request` — same as `protocol::Request`
- enum `bindings::exports::enco::plugin::completion::StopReason` — same as `protocol::StopReason`
- trait `bindings::exports::enco::plugin::completion::Guest` — (no summary)
- type `bindings::exports::enco::plugin::completion::Failure` — (no summary)
- type `bindings::exports::enco::plugin::completion::HttpRequest` — (no summary)
- type `bindings::exports::enco::plugin::completion::HttpResponse` — (no summary)
- type `bindings::exports::enco::plugin::completion::Message` — (no summary)
- type `bindings::exports::enco::plugin::completion::Overflow` — (no summary)
- type `bindings::exports::enco::plugin::completion::Settings` — (no summary)
- type `bindings::exports::enco::plugin::completion::ToolSpec` — (no summary)
- type `bindings::exports::enco::plugin::completion::Usage` — (no summary)

## trait `bindings::exports::enco::plugin::completion::Guest`

`src/lib.rs`

```rust
pub trait Guest
```

### `bindings::exports::enco::plugin::completion::Guest::encode`

```rust
fn encode(settings: Settings, request: Request) -> ::core::result::Result<HttpRequest, Failure>
```

The request that asks the service for this completion.

The host sends it to the endpoint only, with the endpoint's credentials, and records the
response before `decode` reads it.

#### Errors
`provider.bad_request` when the protocol cannot express `request` or `settings.options`.

### `bindings::exports::enco::plugin::completion::Guest::decode`

```rust
fn decode(response: HttpResponse) -> ::core::result::Result<Completion, CompleteError>
```

What the service's response to `encode`'s request means, whatever its status.

A request that got no response never reaches this function: the host reports it as
`provider.network` or `timeout`.

#### Errors
`overflow` when the service turns the request away as larger than the model accepts, as an
HTTP 413 always does. Otherwise `failed`, with the codes `provider.auth`,
`provider.rate_limited`, `provider.server`, `provider.bad_request`, `provider.bad_response`
and `timeout`.

## type `bindings::exports::enco::plugin::completion::Failure`

`src/lib.rs`

```rust
pub type Failure = super::super::super::super::enco::plugin::types::Failure;
```

## type `bindings::exports::enco::plugin::completion::HttpRequest`

`src/lib.rs`

```rust
pub type HttpRequest = super::super::super::super::enco::plugin::types::HttpRequest;
```

## type `bindings::exports::enco::plugin::completion::HttpResponse`

`src/lib.rs`

```rust
pub type HttpResponse = super::super::super::super::enco::plugin::types::HttpResponse;
```

## type `bindings::exports::enco::plugin::completion::Message`

`src/lib.rs`

```rust
pub type Message = super::super::super::super::enco::plugin::types::Message;
```

## type `bindings::exports::enco::plugin::completion::Overflow`

`src/lib.rs`

```rust
pub type Overflow = super::super::super::super::enco::plugin::types::Overflow;
```

## type `bindings::exports::enco::plugin::completion::Settings`

`src/lib.rs`

```rust
pub type Settings = super::super::super::super::enco::plugin::types::Settings;
```

## type `bindings::exports::enco::plugin::completion::ToolSpec`

`src/lib.rs`

```rust
pub type ToolSpec = super::super::super::super::enco::plugin::types::ToolSpec;
```

## type `bindings::exports::enco::plugin::completion::Usage`

`src/lib.rs`

```rust
pub type Usage = super::super::super::super::enco::plugin::types::Usage;
```

# module `enco_sdk::bindings::exports::enco::plugin::lifecycle`

`src/lib.rs`

Describes and checks the component without assigning its registry identity.

- struct `bindings::exports::enco::plugin::lifecycle::Credential` — A secret the host writes into the plugin's requests or frames; the plugin never sees it.
- struct `bindings::exports::enco::plugin::lifecycle::Description` — Plugin-wide facts and requirements.
- struct `bindings::exports::enco::plugin::lifecycle::HeaderPlacement` — A request header that carries a credential.
- enum `bindings::exports::enco::plugin::lifecycle::Location` — Where the host writes a credential; a socket's opening handshake is a request like any other.
- struct `bindings::exports::enco::plugin::lifecycle::Placement` — One place a credential goes, and the only origin that receives it there.
- trait `bindings::exports::enco::plugin::lifecycle::Guest` — (no summary)
- type `bindings::exports::enco::plugin::lifecycle::Failure` — (no summary)
- type `bindings::exports::enco::plugin::lifecycle::Json` — (no summary)

## struct `bindings::exports::enco::plugin::lifecycle::Credential`

`src/lib.rs`

```rust
pub struct Credential {
    pub name: String,
    pub required: bool,
    pub placements: Vec<Placement>,
}
```

A secret the host writes into the plugin's requests or frames; the plugin never sees it.

- `name` — The name the owner maps to a secret's name.
- `required` — Whether registration fails without a secret mapping for it.
- `placements` — Every place the host writes the value, each bound to its origin; at least one.

Implements:

```rust
impl Clone for Credential
impl Debug for Credential
impl PartialEq for Credential
```

## struct `bindings::exports::enco::plugin::lifecycle::Description`

`src/lib.rs`

```rust
pub struct Description {
    pub summary: String,
    pub config_schema: Json,
    pub credentials: Vec<Credential>,
}
```

Plugin-wide facts and requirements.

- `summary` — One line on what the plugin offers.
- `config_schema` — The configuration the plugin accepts, as JSON Schema; only `describe` validates it.
- `credentials` — The credentials the plugin uses.

Implements:

```rust
impl Clone for Description
impl Debug for Description
impl PartialEq for Description
```

## struct `bindings::exports::enco::plugin::lifecycle::HeaderPlacement`

`src/lib.rs`

```rust
pub struct HeaderPlacement {
    pub name: String,
    pub prefix: String,
}
```

A request header that carries a credential.

- `name` — The header's name.
- `prefix` — Text placed before the value, such as `Bearer `.

Implements:

```rust
impl Clone for HeaderPlacement
impl Debug for HeaderPlacement
impl PartialEq for HeaderPlacement
```

## enum `bindings::exports::enco::plugin::lifecycle::Location`

`src/lib.rs`

```rust
pub enum Location {
    Header(HeaderPlacement),
    Path(Vec<String>),
    Frame(String),
}
```

Where the host writes a credential; a socket's opening handshake is a request like any
other.

- `Header` — A request header set to its prefix followed by the value.
- `Path` — Right after whichever of these prefixes the request path starts with.
- `Frame` — In each text frame sent on a socket, at this JSON pointer, where the frame holds `null`.

Implements:

```rust
impl Clone for Location
impl Debug for Location
impl PartialEq for Location
```

## struct `bindings::exports::enco::plugin::lifecycle::Placement`

`src/lib.rs`

```rust
pub struct Placement {
    pub origin: ::core::option::Option<String>,
    pub location: Location,
}
```

One place a credential goes, and the only origin that receives it there.

- `origin` — The destination origin; `*.` covers subdomains. Absent means the service the caller
  selects, such as a channel's base URL, by HTTP or WebSocket.
- `location` — Where in a request or frame to that origin.

Implements:

```rust
impl Clone for Placement
impl Debug for Placement
impl PartialEq for Placement
```

## trait `bindings::exports::enco::plugin::lifecycle::Guest`

`src/lib.rs`

```rust
pub trait Guest
```

### `bindings::exports::enco::plugin::lifecycle::Guest::describe`

```rust
fn describe(config: Json) -> ::core::result::Result<Description, Failure>
```

Describe the component or reject its configuration.

An empty object must be accepted and provide the plugin's minimum capabilities.
Declarations are fixed when the code and settings are registered, so this runs without
network access.

### `bindings::exports::enco::plugin::lifecycle::Guest::probe`

```rust
async fn probe() -> ::core::result::Result<(), Failure>
```

Check the component without network access or owner-specific configuration.

## type `bindings::exports::enco::plugin::lifecycle::Failure`

`src/lib.rs`

```rust
pub type Failure = super::super::super::super::enco::plugin::types::Failure;
```

## type `bindings::exports::enco::plugin::lifecycle::Json`

`src/lib.rs`

```rust
pub type Json = super::super::super::super::enco::plugin::types::Json;
```
