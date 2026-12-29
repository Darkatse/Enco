//! A message as its protocol brings it: who said it where, what it asks for, and what it carries,
//! before the host decides whether to act on it.
use enco_core::{DateTime, MappingOrigin, QuoteKind, Unviewable, Utc};

/// One protocol message, its acceptance key and recorded origin.
pub struct ChannelMessage {
    /// Protocol key accepted at most once, including for commands.
    pub key: String,
    /// What this message asks the host to consider.
    pub input: ChannelInput,
    /// The recorded mapper call and this message's position in its result.
    pub origin: MappingOrigin,
}

/// A conversation's name carried by the protocol, or the locator to fetch it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChannelConversationName {
    /// Carried with the incoming message.
    Name(String),
    /// An opaque locator passed to the mapper's fetch function.
    Fetch(String),
}

/// An incoming message, before host authorization or attachment fetching.
pub struct ChannelInput {
    /// The conversation where replies go.
    pub conversation: String,
    /// The realm this conversation is in, such as a Discord server or a Telegram chat with topics;
    /// `None` for a conversation on its own.
    ///
    /// The owner can declare a realm private.
    pub realm: Option<String>,
    /// The conversation's name, such as a topic's title, when the protocol gives one; it only
    /// names a Session made for the conversation.
    pub conversation_name: Option<ChannelConversationName>,
    /// This message's ID within its conversation.
    pub message: String,
    /// The sender's protocol ID, when reported.
    pub sender: Option<String>,
    /// The sender's display name, when reported.
    pub sender_name: Option<String>,
    /// Whether the conversation is one to one.
    pub direct: bool,
    /// Whether this message addresses the bot.
    pub addressed: bool,
    /// The protocol ID of the message it replies to, when present.
    pub reply_to: Option<String>,
    /// The opaque handle to answer after acceptance and receipt acknowledgment.
    pub respond: Option<String>,
    /// The host action requested by this message.
    pub action: ChannelAction,
}

/// The meaning of an incoming message, independent of protocol command syntax.
pub enum ChannelAction<T = ChannelAttachment, Q = ChannelQuote> {
    /// Text and attachments for the conversation's Session.
    Message(ChannelContent<T, Q>),
    /// List available Sessions.
    Sessions,
    /// Select or create the named Session.
    SelectSession(String),
    /// Stop the conversation's current work.
    Cancel,
    /// Return to the message named by the input's reply target.
    Backtrack,
    /// Show the conversation's Session and its context.
    Status,
    /// Compact the conversation's history when its Session's next Run starts.
    Compact,
    /// Start the conversation over; its earlier messages stay recorded.
    Clear,
    /// Open or close a group to members; absent queries its current setting.
    Everyone(Option<bool>),
    /// Halt a named subtree, or the conversation Session when absent.
    Halt(Option<String>),
    /// Archive a named subtree, or list archivable Sessions when absent.
    Archive(Option<String>),
    /// Take a named root's tree over, or list those there are to take over when absent.
    Takeover(Option<String>),
}

/// An attachment still held by the protocol.
#[derive(Debug)]
pub struct ChannelAttachment {
    /// What the attachment is called: its filename, or what it is when it came without one.
    pub name: String,
    /// The mapper's opaque locator for fetching it.
    pub locator: String,
}

/// What a channel mapper's fetch found at a locator.
#[derive(Debug)]
pub struct Fetched<T> {
    /// The content, or why the protocol cannot provide it.
    pub content: Result<T, String>,
    /// The last recorded fetch call, which holds every response the mapper read; absent only
    /// when a failure carried none.
    pub origin: Option<MappingOrigin>,
}

/// Messages carried by an input, or the protocol locator by which to read them.
#[derive(Debug)]
pub struct ChannelQuote {
    /// Whether the input replies to the messages or forwards them.
    pub kind: QuoteKind,
    /// Content supplied by the protocol or waiting for preparation.
    pub messages: ChannelQuoted,
}

/// The protocol's available representation of quoted content.
#[derive(Debug)]
pub enum ChannelQuoted {
    /// Already carried by this input.
    Messages(Vec<ChannelQuotedMessage>),
    /// An opaque locator passed to the same mapper's fetch function.
    Fetch(String),
    /// Why the protocol cannot supply the messages.
    Unavailable(String),
}

/// One quoted message before the host reads attachments and records owner identity.
#[derive(Debug)]
pub struct ChannelQuotedMessage {
    /// Nesting depth; nested forwards follow their parent one level deeper.
    pub depth: u8,
    /// The sender's protocol ID, when reported.
    pub sender: Option<String>,
    /// The sender's display name, when reported.
    pub sender_name: Option<String>,
    /// The named original conversation, when it was elsewhere.
    pub conversation_name: Option<String>,
    /// When the message was first sent, when reported.
    pub sent_at: Option<DateTime<Utc>>,
    /// The protocol's readable message text.
    pub text: String,
    /// Attachments still held by the protocol, in message order.
    pub attachments: Vec<ChannelAttachment>,
    /// Content that could not be shown, and why.
    pub unviewable: Vec<Unviewable>,
}

/// Text and attachments before or after fetching.
pub struct ChannelContent<T, Q = ChannelQuote> {
    /// The message's text.
    pub text: String,
    /// Attachments in protocol order, before or after attachment fetching.
    pub attachments: Vec<T>,
    /// Content kept only as a description, and why.
    pub unviewable: Vec<Unviewable>,
    /// The messages this input replies to or forwards.
    pub quote: Option<Q>,
}

impl<T, Q> From<String> for ChannelContent<T, Q> {
    fn from(text: String) -> Self {
        Self {
            text,
            attachments: Vec::new(),
            unviewable: Vec::new(),
            quote: None,
        }
    }
}

impl<T, Q> From<&str> for ChannelContent<T, Q> {
    fn from(text: &str) -> Self {
        text.to_owned().into()
    }
}
