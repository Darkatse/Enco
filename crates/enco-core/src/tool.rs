use crate::{BackgroundCommand, ContentHash, FileData, Image, InputSchema, Outgoing, SchemaError};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Map, Value};

/// A model-facing tool contract; its name is unique within a Round snapshot.
///
/// It is recorded only as a [`DisclosedTool`](crate::DisclosedTool).
#[derive(Debug, Clone, PartialEq)]
pub struct ToolSpec {
    /// Name accepted in model tool proposals and matched by dispatch.
    pub name: String,
    /// Instructions explaining the capability to the model.
    pub description: String,
    /// The argument object; dispatch checks every call against it before the tool runs.
    pub input_schema: InputSchema,
    /// Mutation semantics used when recovering an unsettled call.
    pub effect: Effect,
}

impl ToolSpec {
    /// Declare a tool whose arguments are `A`; the schema comes from `A` and its field
    /// documentation.
    pub fn of<A: JsonSchema>(
        name: impl Into<String>,
        description: impl Into<String>,
        effect: Effect,
    ) -> Result<Self, SchemaError> {
        Ok(Self {
            name: name.into(),
            description: description.into(),
            input_schema: InputSchema::of::<A>()?,
            effect,
        })
    }
}

/// Parse a call's arguments into the tool's argument type.
///
/// Dispatch has already checked them against the declared schema, so this fails only on rules the
/// type enforces itself, such as the characters allowed in a plugin name.
pub fn parse_arguments<A: DeserializeOwned>(arguments: Map<String, Value>) -> Result<A, Failure> {
    serde_json::from_value(Value::Object(arguments)).map_err(|error| Failure {
        code: code::TOOL_INVALID_ARGUMENTS.into(),
        message: error.to_string(),
        retryable: false,
    })
}

/// Describes external effects so recovery can settle an interrupted invocation honestly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    /// No effects beyond content committed with settlement; interruption can be retried.
    ReadOnly,
    /// Repeating the same operation produces the same intended effect.
    Idempotent,
    /// An external mutation which must not be blindly repeated.
    SideEffect,
}

/// Known success, known failure, or an effect whose outcome is uncertain, as a tool hands it over.
///
/// It holds the whole value and the bytes of the images and the file. The node that ran the call
/// stores them, and a [`StoredOutcome`] names them.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// The operation returned a known result.
    Ok {
        /// Result returned by the tool.
        value: Value,
        /// Images for the model, in order.
        images: Vec<Vec<u8>>,
        /// Content for the current reply destination, accepted atomically with the settlement.
        outgoing: Option<Outgoing<FileData>>,
        /// The command the call left running, whose end the Session is told in an input.
        background: Option<BackgroundCommand>,
    },
    /// The operation failed with known effects, including cases that never began execution.
    Failed {
        /// Classification and details of the failure.
        failure: Failure,
    },
    /// Effects may already have occurred; never retry automatically.
    Unknown {
        /// Classification and details of the failure.
        failure: Failure,
    },
}

impl Outcome {
    /// The known result of a call that gives a value and nothing else.
    pub fn ok(value: impl Into<Value>) -> Self {
        Self::Ok {
            value: value.into(),
            images: Vec::new(),
            outgoing: None,
            background: None,
        }
    }
}

/// An [`Outcome`] as the settlement of the call records it: the text the model reads, and what is
/// long by address, in the store of the node that has it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StoredOutcome {
    /// Known or uncertain result of execution.
    pub outcome: Settlement,
    /// Exact model-visible result text.
    pub content: String,
    /// Address of the complete text when `content` is only its beginning.
    pub full: Option<ContentHash>,
    /// Images for the model, in order.
    pub images: Vec<Image>,
    /// Content handed to the current reply destination with the settlement.
    pub outgoing: Option<Outgoing>,
    /// The command the call left running.
    pub background: Option<BackgroundCommand>,
}

impl StoredOutcome {
    /// The blobs it names: the complete text, the images and the outgoing file.
    pub fn blobs(&self) -> Vec<ContentHash> {
        let images = self.images.iter().map(|image| image.content);
        let file = self.outgoing.iter().flat_map(|outgoing| &outgoing.file);
        let named = self.full.iter().copied().chain(images);
        named.chain(file.map(|file| file.content)).collect()
    }
}

/// Durable execution outcome, without the text the model reads of it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Settlement {
    /// The operation completed successfully.
    Ok,
    /// The operation failed with known effects.
    Failed {
        /// Classification and details of the failure.
        failure: Failure,
    },
    /// Effects may already have occurred; never retry automatically.
    Unknown {
        /// Classification and details of the failure.
        failure: Failure,
    },
}

/// Stable machine-readable classification with contextual diagnostic text.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Failure {
    /// Stable failure category shared across execution boundaries.
    pub code: String,
    /// Context explaining what failed and how to recover.
    pub message: String,
    /// Whether repeating this request later may succeed.
    pub retryable: bool,
}

/// The single normalization step for raw tool arguments, used by dispatch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Arguments {
    /// Normalized object arguments, not yet checked against the tool's schema.
    Object(Map<String, Value>),
    /// Input that cannot be interpreted as an argument object.
    Invalid {
        /// Original invalid input retained for diagnosis.
        raw: String,
    },
}

impl Arguments {
    /// Normalize empty, null, object and once-double-encoded object arguments.
    pub fn parse(raw: &str) -> Self {
        let text = raw.trim();
        if text.is_empty() || text == "null" {
            return Self::Object(Map::new());
        }
        let parsed = serde_json::from_str::<Value>(text);
        let value = match parsed {
            Ok(Value::String(encoded)) => serde_json::from_str(&encoded).ok(),
            Ok(value) => Some(value),
            Err(_) => None,
        };
        match value {
            Some(Value::Object(arguments)) => Self::Object(arguments),
            _ => Self::Invalid { raw: raw.into() },
        }
    }
}

/// Stable failure codes shared with WIT plugins.
pub mod code {
    /// The target conversation no longer exists in the protocol; the connection forgets its route.
    pub const CHANNEL_CONVERSATION_GONE: &str = "channel.conversation_gone";
    /// The channel mapper cannot resume this protocol state; the connection may restart from none.
    pub const CHANNEL_INVALID_STATE: &str = "channel.invalid_state";
    /// A channel request failed in transport, before a protocol response was read.
    pub const CHANNEL_NETWORK: &str = "channel.network";
    /// A registered configuration table is invalid for the current host.
    pub const CONFIG_INVALID: &str = "config.invalid";

    /// The endpoint's `nodes` leave out this node.
    pub const ENDPOINT_ELSEWHERE: &str = "endpoint.elsewhere";

    /// No active generation exports the caller's required interface.
    pub const PLUGIN_UNAVAILABLE: &str = "plugin.unavailable";
    /// The Round's bound generation has been marked failed.
    pub const PLUGIN_ROLLED_BACK: &str = "plugin.rolled_back";
    /// An explicit deployment or rollback could not be accepted.
    pub const PLUGIN_REJECTED: &str = "plugin.rejected";
    /// A registered component could not be loaded by the runtime.
    pub const PLUGIN_LOAD: &str = "plugin.load";
    /// The component trapped or could not be instantiated or invoked.
    pub const PLUGIN_TRAP: &str = "plugin.trap";
    /// The component returned data that violates its WIT interface contract.
    pub const PLUGIN_CONTRACT: &str = "plugin.contract";
    /// The work was cut off before the operation was settled.
    pub const INTERRUPTED: &str = "interrupted";
    /// A proposed invocation never reached its tool.
    pub const NOT_DISPATCHED: &str = "not_dispatched";
    /// Execution stopped in response to its cancellation token.
    pub const CANCELLED: &str = "cancelled";
    /// The operation exceeded its deadline.
    pub const TIMEOUT: &str = "timeout";
    /// The proposed tool is absent from this Round’s disclosure or snapshot.
    pub const TOOL_UNAVAILABLE: &str = "tool.unavailable";
    /// The tool cannot accept the supplied argument object.
    pub const TOOL_INVALID_ARGUMENTS: &str = "tool.invalid_arguments";
    /// Dispatch refused the call before it reached its tool because a condition of the call does
    /// not hold now; the message names it.
    pub const TOOL_REFUSED: &str = "tool.refused";
    /// A dispatched tool returned a known failure.
    pub const TOOL_FAILED: &str = "tool.failed";
    /// The composer’s plan violates the execution contract.
    pub const PLAN_INVALID: &str = "plan.invalid";
    /// The composer could not prepare a request.
    pub const COMPOSE_FAILED: &str = "compose.failed";
    /// A context source could not read its authoritative content.
    pub const CONTEXT_FAILED: &str = "context.failed";
    /// No valid request fits: the smallest one exceeds the configured window, or the service
    /// keeps turning shrunk requests away as too large.
    pub const CONTEXT_OVERFLOW: &str = "context.overflow";
    /// The Session refers to a profile absent from the current node configuration.
    pub const PROFILE_UNKNOWN: &str = "profile.unknown";
    /// The provider request failed in transport.
    pub const PROVIDER_NETWORK: &str = "provider.network";
    /// The service rejected the configured credentials.
    pub const PROVIDER_AUTH: &str = "provider.auth";
    /// The service asked the caller to slow down.
    pub const PROVIDER_RATE_LIMITED: &str = "provider.rate_limited";
    /// The service returned a server error.
    pub const PROVIDER_SERVER: &str = "provider.server";
    /// The adapter or service rejected the request.
    pub const PROVIDER_BAD_REQUEST: &str = "provider.bad_request";
    /// The service's answer is unusable: it violates the protocol or fails the caller's check.
    pub const PROVIDER_BAD_RESPONSE: &str = "provider.bad_response";
    /// A credential could not be filled from its secret, so nothing was sent with it.
    ///
    /// Returned for a tool plugin's fixed credentials, for an endpoint's call, and when a channel
    /// connection is opened, when a secret the credential is filled from is not open on this
    /// node, or when its value cannot be written where the credential goes, such as a request
    /// header.
    pub const CREDENTIAL_UNAVAILABLE: &str = "credential.unavailable";
}
