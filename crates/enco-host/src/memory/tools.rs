//! The memory tools the model calls: `memory_save`, `memory_update` and `memory_forget` change the
//! memories, and `memory_search` finds them.
use super::{Memories, MemoryError};
use crate::{limits::*, tools::failure::*};
use async_trait::async_trait;
use enco_core::*;
use enco_kernel::{CallContext, CommandEffect, StoreError, SubmitError, Tool};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SaveArguments {
    #[schemars(description = format!("The statement to save, at most {} characters.", Statement::MAX_CHARS))]
    text: Statement,
    /// Whether to pin it, so it appears in every conversation.
    #[serde(default)]
    pinned: bool,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct UpdateArguments {
    /// The memory to correct.
    id: MemoryId,
    #[schemars(description = format!("The corrected statement, at most {} characters.", Statement::MAX_CHARS))]
    text: Option<Statement>,
    /// Whether it is pinned, so it appears in every conversation.
    pinned: Option<bool>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ForgetArguments {
    /// The memory to delete.
    id: MemoryId,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SearchArguments {
    /// What to look for.
    query: String,
    /// The most memories to return.
    #[serde(default = "default_recall")]
    #[schemars(range(min = 1, max = MEMORY_RECALL_MAX))]
    limit: u64,
}

fn default_recall() -> u64 {
    MEMORY_RECALL_DEFAULT
}

/// A tool that changes the memories.
#[derive(Clone, Copy)]
enum Change {
    Save,
    Update,
    Forget,
}

/// What a call of such a tool asks for.
enum ChangeCall {
    Save(SaveArguments),
    Update(UpdateArguments),
    Forget(ForgetArguments),
}

impl Change {
    const ALL: [Self; 3] = [Self::Save, Self::Update, Self::Forget];

    fn spec(self) -> Result<ToolSpec, SchemaError> {
        match self {
            Self::Save => ToolSpec::of::<SaveArguments>(
                "memory_save",
                "Save a durable fact about the owner as one self-contained statement. Include dates \
                 when time-bound. Pin only facts useful in almost every conversation.",
                Effect::SideEffect,
            ),
            Self::Update => ToolSpec::of::<UpdateArguments>(
                "memory_update",
                "Correct a saved memory by its id. Supply text, pinned, or both; correction replaces \
                 the old statement.",
                Effect::SideEffect,
            ),
            Self::Forget => ToolSpec::of::<ForgetArguments>(
                "memory_forget",
                "Delete a memory by its id. Past conversations still show what was said in them.",
                Effect::SideEffect,
            ),
        }
    }

    fn parse(self, arguments: Map<String, Value>) -> Result<ChangeCall, Failure> {
        Ok(match self {
            Self::Save => ChangeCall::Save(parse_arguments(arguments)?),
            Self::Update => {
                let update: UpdateArguments = parse_arguments(arguments)?;
                if update.text.is_none() && update.pinned.is_none() {
                    return Err(invalid("provide text, pinned, or both"));
                }
                ChangeCall::Update(update)
            }
            Self::Forget => ChangeCall::Forget(parse_arguments(arguments)?),
        })
    }

    /// What it does to a memory, as its messages say it.
    fn done(self) -> &'static str {
        match self {
            Self::Save => "saved",
            Self::Update => "corrected",
            Self::Forget => "forgotten",
        }
    }

    /// The outcome of a call whose change failed with `error`.
    fn failed(self, error: SubmitError) -> Outcome {
        let message = match error {
            SubmitError::Control(error) => match error.effect() {
                CommandEffect::Unknown => {
                    tracing::warn!(%error, "it is not known what came of a change to the memories");
                    return self.unanswered();
                }
                CommandEffect::Nothing => format!("nothing was {}: {error}", self.done()),
            },
            SubmitError::Store(error) => error.to_string(),
        };
        Outcome::Failed {
            failure: failure(code::TOOL_FAILED, message),
        }
    }

    /// The outcome of a call whose change may have been made, or may yet be: no decision on it has
    /// reached this node.
    fn unanswered(self) -> Outcome {
        // The decision and the memory arrive together, so a search made now would find nothing and
        // seem to say that the memory was not saved. Correcting or forgetting twice does no harm.
        let advice = match self {
            Self::Save => {
                ", so memory_search cannot tell yet; search for it later, before you save it a second time"
            }
            Self::Update | Self::Forget => "",
        };
        let message = format!(
            "no answer has reached this node on whether this was {}{advice}",
            self.done()
        );
        Outcome::Unknown {
            failure: failure(code::INTERRUPTED, message),
        }
    }
}

fn answered(value: Value) -> Outcome {
    Outcome::Ok {
        value,
        images: vec![],
        outgoing: None,
    }
}

fn saved(id: MemoryId) -> Outcome {
    answered(json!({ "id": id }))
}

/// `existed` says whether there was a memory `id` to correct.
fn updated(id: MemoryId, existed: bool) -> Outcome {
    if existed {
        return answered(json!({ "id": id }));
    }
    Outcome::Failed {
        failure: failure(code::TOOL_FAILED, format!("memory {id} does not exist")),
    }
}

/// `existed` says whether there was a memory to forget.
fn forgotten(existed: bool) -> Outcome {
    answered(json!({ "forgotten": existed }))
}

fn code() -> NativeCode {
    NativeCode {
        name: "host-memory".into(),
        version: env!("CARGO_PKG_VERSION").into(),
    }
}

struct ChangeTool {
    memories: Arc<Memories>,
    change: Change,
    spec: ToolSpec,
}

#[async_trait]
impl Tool for ChangeTool {
    fn code(&self) -> NativeCode {
        code()
    }

    fn spec(&self) -> ToolSpec {
        self.spec.clone()
    }

    fn uses_machine(&self) -> bool {
        // Every node has the same memories.
        false
    }

    async fn call(&self, ctx: CallContext, arguments: Map<String, Value>) -> Outcome {
        let command = CommandId::tool_call(ctx.call);
        let memories = &self.memories;
        let outcome = match self.change.parse(arguments) {
            Err(failure) => return Outcome::Failed { failure },
            Ok(ChangeCall::Save(SaveArguments { text, pinned })) => {
                memories.save(command, text, pinned).await.map(saved)
            }
            Ok(ChangeCall::Update(UpdateArguments { id, text, pinned })) => {
                let existed = memories.update(command, id, text, pinned).await;
                existed.map(|existed| updated(id, existed))
            }
            Ok(ChangeCall::Forget(ForgetArguments { id })) => {
                memories.forget(command, id).await.map(forgotten)
            }
        };
        outcome.unwrap_or_else(|error| self.change.failed(error))
    }

    async fn interrupted_call(
        &self,
        call: CallId,
        arguments: Map<String, Value>,
    ) -> Option<Outcome> {
        let command = CommandId::tool_call(call);
        let store = &self.memories.store;
        let outcome = match self.change.parse(arguments) {
            Err(failure) => return Some(Outcome::Failed { failure }),
            Ok(ChangeCall::Save(_)) => known(call, store.memory_saved_by(command).await).map(saved),
            Ok(ChangeCall::Update(UpdateArguments { id, .. })) => {
                let existed = known(call, store.memory_updated_by(command).await);
                existed.map(|existed| updated(id, existed))
            }
            Ok(ChangeCall::Forget(_)) => {
                known(call, store.memory_forgotten_by(command).await).map(forgotten)
            }
        };
        Some(outcome.unwrap_or_else(|| self.change.unanswered()))
    }
}

/// What the interrupted `call` came to, when this node knows; a decision that cannot be read is not
/// known either.
fn known<T>(call: CallId, decided: Result<Option<T>, StoreError>) -> Option<T> {
    decided.unwrap_or_else(|error| {
        tracing::error!(%error, %call, "the decision on an interrupted call was not read");
        None
    })
}

fn search_spec() -> Result<ToolSpec, SchemaError> {
    ToolSpec::of::<SearchArguments>(
        "memory_search",
        "Search saved memories by meaning and keywords. Current records override old \
         statements. When searching by meaning is unavailable, the result says so.",
        Effect::ReadOnly,
    )
}

struct SearchTool {
    memories: Arc<Memories>,
    spec: ToolSpec,
}

#[async_trait]
impl Tool for SearchTool {
    fn code(&self) -> NativeCode {
        code()
    }

    fn spec(&self) -> ToolSpec {
        self.spec.clone()
    }

    fn uses_machine(&self) -> bool {
        // Every node has the same memories.
        false
    }

    async fn call(&self, ctx: CallContext, arguments: Map<String, Value>) -> Outcome {
        match self.search(arguments, &ctx.cancel).await {
            Ok(value) => answered(value),
            Err(failure) => Outcome::Failed { failure },
        }
    }
}

impl SearchTool {
    async fn search(
        &self,
        arguments: Map<String, Value>,
        cancel: &CancellationToken,
    ) -> Result<Value, Failure> {
        let SearchArguments { query, limit } = parse_arguments(arguments)?;
        let recall = self.memories.recall(&query, cancel).await;
        let recall = recall.map_err(|error| {
            let code = match error {
                MemoryError::Cancelled => code::CANCELLED,
                MemoryError::Registry(_) | MemoryError::Store(_) | MemoryError::Index(_) => {
                    code::TOOL_FAILED
                }
            };
            failure(code, error.to_string())
        })?;
        let notice = recall.keywords_only_notice();
        let rows: Vec<_> = recall
            .memories
            .into_iter()
            .take(limit as usize)
            .map(|m| json!({ "id": m.id, "text": m.text, "pinned": m.pinned }))
            .collect();
        let mut value = json!({ "memories": rows });
        if let Some(notice) = notice {
            value["note"] = notice.into();
        }
        Ok(value)
    }
}

/// The memory tools' declarations, available before their handlers exist.
pub fn memory_tool_specs() -> Result<Vec<ToolSpec>, SchemaError> {
    let changes = Change::ALL.into_iter().map(Change::spec);
    changes.chain([search_spec()]).collect()
}

/// The memory tools, `memory_save`, `memory_update`, `memory_forget` and `memory_search`, acting
/// on `memories`.
pub fn memory_tools(memories: Arc<Memories>) -> Result<Vec<Arc<dyn Tool>>, SchemaError> {
    let mut tools: Vec<Arc<dyn Tool>> = Vec::new();
    for change in Change::ALL {
        tools.push(Arc::new(ChangeTool {
            memories: memories.clone(),
            change,
            spec: change.spec()?,
        }));
    }
    tools.push(Arc::new(SearchTool {
        spec: search_spec()?,
        memories,
    }));
    Ok(tools)
}
