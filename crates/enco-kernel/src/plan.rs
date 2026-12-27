use crate::{Budget, ComposeInput, CompositionPlan, ProviderRequest, Transcript};
use enco_core::*;
use std::collections::HashSet;

#[derive(Debug, thiserror::Error)]
#[error("invalid context plan: {0}")]
pub(crate) struct PlanError(pub String);

/// Check a composer's plan against the Round and the budget of the target it is for, and freeze
/// the Round's tool definitions with it.
pub(crate) fn bind(
    draft: CompositionPlan,
    input: &ComposeInput,
    purpose: AttemptPurpose,
    budget: &Budget,
) -> Result<ContextPlan, PlanError> {
    let max_output_tokens = std::num::NonZeroU32::new(draft.max_output_tokens)
        .filter(|limit| *limit <= budget.max_output_tokens)
        .ok_or_else(|| {
            PlanError(format!(
                "output limit {} is not between 1 and the target's {}",
                draft.max_output_tokens, budget.max_output_tokens
            ))
        })?;
    let mut names = HashSet::new();
    let tools = draft
        .tools
        .into_iter()
        .map(|name| {
            let mut offered = input.tools.iter();
            let spec = offered
                .find(|spec| spec.name == name)
                .ok_or_else(|| PlanError(format!("tool {name} is outside the Round snapshot")))?;
            if !names.insert(name) {
                return Err(PlanError(format!("tool {} is duplicated", spec.name)));
            }
            Ok(DisclosedTool::from(spec))
        })
        .collect::<Result<_, _>>()?;
    let plan = ContextPlan {
        items: draft.items,
        tools,
        max_output_tokens,
        omitted: draft
            .omitted
            .into_iter()
            .chain(input.omitted.iter().cloned())
            .collect(),
    };
    if plan.items.is_empty() {
        return Err(PlanError("no messages".into()));
    }
    let messages = messages(&plan, &input.transcript)?;
    let has_images = messages
        .iter()
        .flat_map(|(message, _)| &message.parts)
        .any(|part| matches!(part, Part::Image(_)));
    if has_images
        && (purpose == AttemptPurpose::Compaction
            || !input.reply.accepts.contains(&Modality::Image))
    {
        return Err(PlanError(
            "this request target does not accept images".into(),
        ));
    }
    validate_messages(&messages)?;
    if purpose == AttemptPurpose::Compaction && !plan.tools.is_empty() {
        return Err(PlanError("compaction must not disclose tools".into()));
    }
    if purpose == AttemptPurpose::Reply
        && input
            .lifeline
            .iter()
            .any(|name| plan.disclosed(name).is_none())
    {
        return Err(PlanError("reply omitted a required lifeline tool".into()));
    }
    Ok(plan)
}

pub(crate) fn resolve(
    plan: &ContextPlan,
    transcript: &Transcript,
    target: PluginId,
) -> Result<ProviderRequest<Image>, PlanError> {
    Ok(ProviderRequest {
        messages: messages(plan, transcript)?
            .into_iter()
            .map(|(message, provider)| {
                let own_extensions = provider.is_some_and(|code| code.plugin == target);
                Message {
                    role: message.role,
                    parts: message
                        .parts
                        .into_iter()
                        .filter(|part| own_extensions || !matches!(part, Part::Extension(_)))
                        .collect(),
                }
            })
            .collect(),
        tools: plan.tools.clone(),
        max_output_tokens: plan.max_output_tokens,
    })
}

/// Whether `transcript` still holds every Log item `plan` carries, so the plan can be read
/// against the conversation as it now stands.
pub(crate) fn held(plan: &ContextPlan, transcript: &Transcript) -> bool {
    plan.items.iter().all(|item| match item {
        PlanItem::Message(_) => true,
        PlanItem::Log { pos, .. } => transcript
            .items
            .binary_search_by_key(pos, |item| item.pos)
            .is_ok(),
    })
}

/// The messages that `plan` sends, each with the Provider code whose reply it is.
///
/// Every item sends something, so what a plan holds is what the model is told. Whether the model
/// knows a node is read from the plan, and relies on that.
fn messages(
    plan: &ContextPlan,
    transcript: &Transcript,
) -> Result<Vec<(Message, Option<CodeRef>)>, PlanError> {
    let mut messages = Vec::with_capacity(plan.items.len());
    for item in &plan.items {
        match item {
            PlanItem::Message(inline) => messages.push((written(inline)?, None)),
            PlanItem::Log { pos, images, note } => {
                let item = transcript
                    .items
                    .binary_search_by_key(pos, |item| item.pos)
                    .map(|index| &transcript.items[index])
                    .map_err(|_| {
                        PlanError(format!(
                            "Log position {pos:?} is not in the recorded transcript"
                        ))
                    })?;
                let message = Message {
                    role: item.message.role,
                    parts: item
                        .message
                        .parts
                        .iter()
                        .filter(|part| *images || !matches!(part, Part::Image(_)))
                        .cloned()
                        .collect(),
                };
                if note.is_none() && message.parts.is_empty() {
                    return Err(PlanError(format!(
                        "Log position {pos:?} has nothing to send, and no note says what it is"
                    )));
                }
                if let Some(note) = note {
                    messages.push((written(note)?, None));
                }
                if !message.parts.is_empty() {
                    messages.push((message, item.provider()));
                }
            }
        }
    }
    Ok(messages)
}

/// The message that `inline` sends; fails when its text is blank, which says nothing.
fn written(inline: &Inline) -> Result<Message, PlanError> {
    let Inline {
        role,
        text,
        sources: _,
    } = inline;
    if text.trim().is_empty() {
        return Err(PlanError("the composer wrote a blank text".into()));
    }
    Ok(Message::text(*role, text.clone()))
}

fn validate_messages(messages: &[(Message, Option<CodeRef>)]) -> Result<(), PlanError> {
    let mut pending = std::collections::HashMap::new();
    for (message, _) in messages {
        if message.role == Role::Tool {
            let Some((Part::ToolResult(result), images)) = message.parts.split_first() else {
                return Err(PlanError("tool message must start with its result".into()));
            };
            if images.iter().any(|part| !matches!(part, Part::Image(_))) {
                return Err(PlanError(
                    "tool result may only be followed by images".into(),
                ));
            }
            if pending.remove(&result.call) != Some(result.provider_id.as_str()) {
                return Err(PlanError("tool result has no matching pending call".into()));
            }
            continue;
        }
        if !pending.is_empty() {
            return Err(PlanError(
                "assistant calls are missing adjacent tool results".into(),
            ));
        }
        for part in &message.parts {
            match (&message.role, part) {
                (Role::System | Role::User | Role::Assistant, Part::Text { .. })
                | (Role::Assistant, Part::Extension(_))
                | (Role::User, Part::Image(_)) => {}
                (Role::Assistant, Part::ToolCall(call)) => {
                    if pending.insert(call.id, call.provider_id.as_str()).is_some() {
                        return Err(PlanError("duplicate call identity".into()));
                    }
                }
                _ => {
                    return Err(PlanError(
                        "message contains content incompatible with its role".into(),
                    ));
                }
            }
        }
    }
    if !pending.is_empty() {
        return Err(PlanError(
            "request ends before tool calls are settled".into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
