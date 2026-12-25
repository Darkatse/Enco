//! Renders the request head, recording which instruction and memory sources it includes.
//!
//! A later request extends this one only while its head is the same, so the head holds nothing
//! that comes and goes with the conversation or the node: the paths in it start with
//! `$ENCO_HOME`, and [`crate::status`] tells how things stand now.
use crate::composer::*;
use crate::{HOME, estimate_tokens, failure_value, limits::*};
use chrono::Utc;
use chrono_tz::Tz;
use enco_sdk::types::Role;

/// The owner instructions, relative to the home.
const OWNER_FILE: &str = "AGENTS.md";
/// The kernel's tool that delegates to a child Session.
const SESSION_SEND: &str = "session_send";

pub(super) fn system(
    input: &ComposeInput,
    timezone: Tz,
    pinned: &[&Memory],
    omitted: &mut Vec<Omission>,
) -> Inline {
    let mut text = if input.safe_mode.is_some() {
        include_str!("prompts/safe_mode.md")
    } else {
        include_str!("prompts/system.md")
    }
    .trim()
    .to_string();
    // The safe-mode prompt keeps to recovery, and a Session without the owner's context is not
    // told of the owner's nodes.
    if input.safe_mode.is_none() && input.owner_context.is_some() {
        text.push_str("\n\n");
        text.push_str(include_str!("prompts/nodes.md").trim());
    }
    append_delegation(&mut text, input);
    let profile_file = format!("profiles/{}.md", input.session.profile);
    // Without the owner's context the owner instructions are not this Session's to read or edit.
    let owner_line = if input.owner_context.is_some() {
        format!("\n- Owner instructions: {HOME}/{OWNER_FILE}")
    } else {
        String::new()
    };
    text.push_str(&format!(
        "\n\n## Environment\n- Home: {HOME} (config.toml, profiles/, plugins/, and node/ for this node alone)\n- Manual: {HOME}/manual (start with README.md; generated, so edits are lost){owner_line}\n- Profile instructions: {HOME}/{profile_file}\n- Session: {}\n- Time zone: {} (UTC{})",
        input.session.name,
        input.timezone,
        Utc::now().with_timezone(&timezone).format("%:z")
    ));
    if let Some(parent) = &input.session.parent {
        text.push_str(&format!("\n- Parent Session: {}", parent.name));
    }
    // This is said of the model before any image comes up, so the first one leaves the head as
    // it was.
    if !input.reply.accepts.contains(&Modality::Image) {
        text.push_str("\n\nYou cannot view images with this reply model. Where one comes up, you see its file path instead; use tools to work with the file when needed.");
    }
    append_safe_mode(&mut text, input);
    let mut sources = Vec::new();
    let budget = file_budget(&input.reply.budget);
    let owner_instructions = input
        .owner_context
        .as_ref()
        .and_then(|owner| owner.instructions.as_ref());
    for (label, file, instructions) in [
        ("Owner instructions", OWNER_FILE, owner_instructions),
        (
            "Profile instructions",
            profile_file.as_str(),
            input.profile_instructions.as_ref(),
        ),
    ] {
        if let Some(instructions) = instructions {
            append_instructions(
                &mut text,
                &mut sources,
                omitted,
                budget,
                label,
                file,
                instructions,
            );
        }
    }
    append_memories(&mut text, &mut sources, pinned, "## Your pinned memories");
    if let Some(summary) = &input.transcript.summary {
        section(
            &mut text,
            "Your summary of the earlier conversation",
            summary,
        );
    }
    Inline {
        role: Role::System,
        text,
        sources,
    }
}

fn append_delegation(text: &mut String, input: &ComposeInput) {
    if can_delegate(input) {
        text.push_str("\n\n");
        text.push_str(include_str!("prompts/delegation.md").trim());
    }
    // The safe-mode prompt keeps to recovery.
    if let (None, Some(parent)) = (&input.safe_mode, &input.session.parent) {
        text.push_str(&format!(
            "\n\nReporting to `{0}`\n- `{0}` delegated to this Session; your replies and message_send go to the one you are currently replying to: `{0}`, or the owner when the owner spoke to you after `{0}` did.\n- In your reply, state what you did, how you verified it, what remains uncertain, and where the results are so `{0}` can check them. If you need a tool you do not have, say so in your reply so `{0}` can handle it.",
            parent.name
        ));
    }
}

/// Explain why the Session is in safe mode, and until when.
fn append_safe_mode(text: &mut String, input: &ComposeInput) {
    match &input.safe_mode {
        Some(SafeMode::Owner) => text.push_str(
            "\n\n## Recovery\nThe owner enabled safe mode. Normal operation resumes once the owner disables it.",
        ),
        Some(SafeMode::Failed(failure)) => text.push_str(&format!(
            "\n\n## Recovery\nThis Run failed with the current configuration and code, so safe mode uses factory code and the recovery tools. Normal operation resumes at the next Round after a deployment, a rollback or applying changed configuration, or at the next Run.\nRecorded failure: {}",
            failure_value(failure),
        )),
        None => {}
    }
}

/// Whether this Session may delegate to child Sessions.
pub(super) fn can_delegate(input: &ComposeInput) -> bool {
    input
        .capabilities
        .iter()
        .any(|capability| capability.spec.name == SESSION_SEND)
}

/// The memories offered this Round; none without the owner's context.
pub(super) fn memories(input: &ComposeInput) -> &[Memory] {
    input
        .owner_context
        .as_ref()
        .map_or(&[], |owner| &owner.memories)
}

pub(super) fn memory_source(memory: &Memory) -> Source {
    Source {
        id: format!("memory:{}", memory.id),
        hash: enco_sdk::source_hash(&memory.text),
    }
}

pub(super) fn select_memories<'a>(
    candidates: impl Iterator<Item = &'a Memory>,
    remaining: &mut u32,
    omitted: &mut Vec<Omission>,
) -> Vec<&'a Memory> {
    let mut selected = Vec::new();
    for candidate in candidates {
        let size = estimate_tokens(&candidate.text);
        if size <= *remaining {
            *remaining -= size;
            selected.push(candidate);
        } else {
            omitted.push(Omission {
                source: format!("memory:{}", candidate.id),
                reason: format!("memory budget ({MEMORY_PERCENT}% of the context window) exceeded"),
            });
        }
    }
    selected
}

pub(super) fn append_memories(
    text: &mut String,
    sources: &mut Vec<Source>,
    memories: &[&Memory],
    heading: &str,
) {
    if memories.is_empty() {
        return;
    }
    if !text.is_empty() {
        text.push_str("\n\n");
    }
    text.push_str(heading);
    for memory in memories {
        text.push_str(&format!("\n- {} (id: {})", memory.text, memory.id));
        sources.push(memory_source(memory));
    }
}

fn section(text: &mut String, title: &str, body: &str) {
    if !body.is_empty() {
        text.push_str(&format!("\n\n## {title}\n{body}"));
    }
}

/// Renders one file of standing instructions within its own budget, or records why it is left out.
fn append_instructions(
    text: &mut String,
    sources: &mut Vec<Source>,
    omitted: &mut Vec<Omission>,
    budget: u32,
    label: &str,
    file: &str,
    instructions: &str,
) {
    let source = format!("instructions:{file}");
    if estimate_tokens(instructions) <= budget {
        section(text, &format!("{label} ({file})"), instructions);
        sources.push(Source {
            id: source,
            hash: enco_sdk::source_hash(instructions),
        });
    } else {
        omitted.push(Omission {
            source,
            reason: format!("instructions exceed {FILE_PERCENT}% of the context window"),
        });
    }
}
