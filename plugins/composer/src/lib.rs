//! Plans model requests from recorded history, standing instructions and memories within the
//! model's window.
mod background;
mod compaction;
mod compose;
mod contact;
mod context;
mod cut;
mod history;
mod images;
mod limits;
mod node;
mod overflow;
mod quotes;
mod roam;
mod status;
mod stopped;

use bindings::exports::enco::plugin::{composer, lifecycle};
use enco_sdk::types::Failure;
use serde::Deserialize;

enco_sdk::export!(composer, Plugin);

/// The home as a plan writes it, which every node reads as its own.
const HOME: &str = "$ENCO_HOME";

struct Plugin;

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Options {
    /// Percentage of the reply model's context window at which history is compacted.
    #[serde(default = "default_compact_at")]
    #[schemars(range(min = 1, max = 100))]
    pub compact_at: u32,
}

fn default_compact_at() -> u32 {
    limits::COMPACTION_TRIGGER_PERCENT
}

impl lifecycle::Guest for Plugin {
    fn describe(config: String) -> Result<lifecycle::Description, Failure> {
        enco_sdk::protocol::empty_config(&config)?;
        Ok(lifecycle::Description {
            summary: "Builds model requests from recorded history, instructions and memories"
                .into(),
            config_schema: r#"{"type":"object","additionalProperties":false}"#.into(),
            credentials: vec![],
        })
    }

    async fn probe() -> Result<(), Failure> {
        Ok(())
    }
}

impl composer::Guest for Plugin {
    fn options_schema(_config: String) -> String {
        enco_sdk::input_schema::<Options>().to_string()
    }

    fn compose(
        options: String,
        input: crate::composer::ComposeInput,
    ) -> Result<crate::composer::Composition, Failure> {
        let options: Options = enco_sdk::parse_options(&options)?;
        compose::compose(&input, &options)
    }
}

fn failed(message: impl Into<String>) -> Failure {
    enco_sdk::protocol::failure("compose.failed", message, false)
}

/// A failure as the JSON object the agent reads: its code, message and whether it may pass.
fn failure_value(failure: &Failure) -> serde_json::Value {
    serde_json::json!({
        "code": failure.code,
        "message": failure.message,
        "retryable": failure.retryable,
    })
}

// Budgeting uses a conservative estimate; the Provider reports actual usage.
fn tokens(bytes: usize) -> u32 {
    u32::try_from(bytes.div_ceil(3)).unwrap_or(u32::MAX)
}

fn estimate_tokens(text: &str) -> u32 {
    tokens(text.len())
}

/// Log positions order by epoch, then sequence.
fn key(pos: &crate::composer::LogPos) -> (u64, u64) {
    (pos.epoch, pos.seq)
}

/// The input `item` records; none for what the Agent said or did, for where the Session is and for
/// what another node is like.
fn consumed(item: &crate::composer::TranscriptItem) -> Option<&crate::composer::Event> {
    match &item.fact {
        crate::composer::TranscriptFact::Input(event) => Some(event),
        _ => None,
    }
}

fn inline(role: enco_sdk::types::Role, text: impl Into<String>) -> crate::composer::PlanItem {
    crate::composer::PlanItem::Message(crate::composer::Inline {
        role,
        text: text.into(),
        sources: vec![],
    })
}

#[cfg(test)]
mod tests;
