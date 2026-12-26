//! An Attempt: what a request to a model was for, and what came of it.
use crate::{Failure, Message};
use serde::{Deserialize, Serialize};

/// Whether the model is replying or summarizing prior rounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AttemptPurpose {
    /// A reply whose tool calls may be dispatched.
    Reply,
    /// A summary request whose output replaces earlier context.
    Compaction,
}

/// The durable settlement of a provider attempt.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AttemptResult {
    /// The operation completed normally.
    Completed {
        /// Accepted Assistant output, including tool proposals and adapter extensions.
        message: Message,
        /// Provider-reported token usage.
        usage: Usage,
        /// Provider-reported stop condition.
        stop: StopReason,
    },
    /// The operation stopped with a known failure.
    Failed {
        /// Classification and details of the failure.
        failure: Failure,
    },
    /// The service turned the request away as larger than the model accepts.
    Overflow {
        /// What the service said about the request.
        overflow: Overflow,
    },
}

impl AttemptResult {
    /// Why this result uses up its combination's allowance for `purpose`.
    ///
    /// That is its failure, or why a completion cannot be used, which stays recorded as the service
    /// answered it. Absent for a usable completion, and for an overflow: a request turned away as
    /// too large asks for a smaller request on the same combination, not another candidate.
    pub fn failure(&self, purpose: AttemptPurpose) -> Option<Failure> {
        match self {
            Self::Failed { failure } => Some(failure.clone()),
            Self::Overflow { .. } => None,
            Self::Completed { message, stop, .. } => {
                let empty = message.joined_text().trim().is_empty();
                let problem = match purpose {
                    // A cut-off summary would replace history it never finished covering.
                    AttemptPurpose::Compaction if *stop == StopReason::MaxTokens => {
                        "a summary cut off at max_output_tokens"
                    }
                    AttemptPurpose::Compaction if empty => "an empty summary",
                    AttemptPurpose::Reply if empty && message.tool_calls().next().is_none() => {
                        "no text or tool calls"
                    }
                    AttemptPurpose::Reply | AttemptPurpose::Compaction => return None,
                };
                Some(Failure {
                    code: crate::code::PROVIDER_BAD_RESPONSE.into(),
                    message: format!(
                        "provider returned {problem}; stop: {}",
                        serde_json::json!(stop)
                    ),
                    retryable: false,
                })
            }
        }
    }
}

/// A service's refusal of a request larger than its model accepts, with the numbers it gave.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Overflow {
    /// The request's input as the service counted it, when it says; above `accepted` when both
    /// are present.
    pub counted: Option<u64>,
    /// The most input the service accepts for this request, when it says, after any output it
    /// counts against the same window.
    pub accepted: Option<u64>,
    /// What the service said.
    pub message: String,
}

impl Overflow {
    /// This refusal as a failure, for a caller that cannot send a smaller request.
    ///
    /// It ends a Round that has shrunk its request as often as it may, and reports a configuration
    /// probe the service turned away.
    pub fn failure(&self) -> Failure {
        Failure {
            code: crate::code::CONTEXT_OVERFLOW.into(),
            message: format!(
                "the service turned the request away as too large: {}",
                self.message
            ),
            retryable: false,
        }
    }
}

/// Token counts reported by the provider.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Usage {
    /// Total input tokens reported by the provider.
    pub input_tokens: u64,
    /// Total output tokens reported by the provider.
    pub output_tokens: u64,
    /// Cached input tokens, if the provider reports them.
    pub cached_input_tokens: Option<u64>,
}

/// Provider-reported completion boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StopReason {
    /// The provider finished its reply.
    EndTurn,
    /// The provider requested tools.
    ToolCalls,
    /// The output limit was reached.
    MaxTokens,
    /// A provider-specific stopping condition.
    Other,
}
