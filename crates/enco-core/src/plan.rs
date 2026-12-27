use crate::{ContentHash, Effect, LogPos, Role, ToolSpec};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The complete request plan, recorded by content address before sending.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContextPlan {
    /// What the request holds, in order.
    pub items: Vec<PlanItem>,
    /// The tools disclosed to the model, each name once.
    pub tools: Vec<DisclosedTool>,
    /// The most tokens the reply may use, within the budget of the target the plan is for.
    pub max_output_tokens: std::num::NonZeroU32,
    /// Reasons content was not included in this request.
    pub omitted: Vec<Omission>,
}

impl ContextPlan {
    /// The plan's identity: the address of its complete JSON, whatever form stores it.
    pub fn hash(&self) -> Result<ContentHash, serde_json::Error> {
        serde_json::to_vec(self).map(|bytes| ContentHash::of(&bytes))
    }

    /// The tool called `name` as this plan disclosed it; none when it disclosed none, so that a
    /// call of it is refused.
    pub fn disclosed(&self, name: &str) -> Option<&DisclosedTool> {
        self.tools.iter().find(|tool| tool.name == name)
    }
}

/// A tool as a plan disclosed it to the model, kept verbatim.
///
/// A recorded schema is read back as it was sent and never checked again, so plans recorded under
/// earlier rules stay readable.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DisclosedTool {
    /// Name the model proposes calls by.
    pub name: String,
    /// Instructions the model read.
    pub description: String,
    /// The argument schema as sent.
    pub input_schema: Value,
    /// Mutation semantics declared with the tool.
    pub effect: Effect,
}

impl From<&ToolSpec> for DisclosedTool {
    fn from(spec: &ToolSpec) -> Self {
        Self {
            name: spec.name.clone(),
            description: spec.description.clone(),
            input_schema: spec.input_schema.to_value(),
            effect: spec.effect,
        }
    }
}

/// One item of a request: words the composer wrote, or a fact of the Log.
///
/// Every item of a plan sends the model something.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PlanItem {
    /// Words of the composer that go with no single fact.
    Message(Inline),
    /// A fact of this Session's Log: what the composer says of it, then its canonical message.
    Log {
        /// Entry whose canonical message is sent.
        pos: LogPos,
        /// Whether all images of the entry are sent with it, or none.
        images: bool,
        /// What the composer says of the fact; a fact whose own message sends nothing has one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        note: Option<Inline>,
    },
}

/// Words the composer wrote, sent and recorded verbatim.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Inline {
    /// Who speaks them.
    pub role: Role,
    /// The words.
    pub text: String,
    /// The sources they render, in rendering order.
    pub sources: Vec<Source>,
}

/// A source that the composer's words render, named and hashed by the composer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Source {
    /// The composer's name for the source, such as `memory:<id>`.
    pub id: String,
    /// Content hash of the source's original text, before formatting.
    pub hash: ContentHash,
}

/// A visible explanation of content excluded from this request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Omission {
    /// Identifier of the omitted content, such as `memory:<id>`.
    pub source: String,
    /// Explanation visible during request inspection.
    pub reason: String,
}
