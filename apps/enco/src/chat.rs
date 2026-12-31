#![expect(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "this module is the terminal chat interface"
)]
use crate::{
    client::Client,
    output::show_note,
    paths::Paths,
    protocol::{FullNodeCommand, ServerMessage},
    roam::stayed,
};
use anyhow::Result;
use enco_core::*;
use std::collections::HashMap;
use tokio::io::{AsyncBufReadExt, BufReader};

pub(crate) async fn chat(paths: &Paths, session: String) -> Result<()> {
    let mut client = Client::connect(&paths.socket()).await?;
    let SessionRef { id, name } = client.subscribe(&session).await?;
    let session = id.to_string();
    let mut input = BufReader::new(tokio::io::stdin()).lines();
    let mut purposes = HashMap::new();
    let mut safe_noted = false;
    loop {
        tokio::select! {
            line = input.next_line() => {
                let Some(line) = line? else { return Ok(()); };
                match line.as_str() {
                    "/quit" => return Ok(()),
                    "/cancel" => { client.send(FullNodeCommand::Cancel { session: session.clone() }).await?; }
                    "/halt" => { client.send(FullNodeCommand::Halt { session: session.clone() }).await?; }
                    blank if blank.trim().is_empty() => {},
                    _ => {
                        client.send(FullNodeCommand::Send {
                            session: session.clone(), text: line, files: Vec::new(), event_id: EventId::new(), subscribe: false,
                        }).await?;
                    }
                }
            }
            line = client.reader.next_line() => {
                let Some(line) = line? else { return Ok(()); };
                match serde_json::from_str::<ServerMessage>(&line)? {
                    ServerMessage::Entry { entry } => render(paths, &name, *entry, &mut purposes, &mut safe_noted),
                    ServerMessage::Error { code, message, .. } => eprintln!("! {code}: {message}"),
                    ServerMessage::Ok { data, .. } => show_note(&data),
                }
            }
        }
    }
}

fn render(
    paths: &Paths,
    session: &SessionName,
    entry: Entry,
    purposes: &mut HashMap<AttemptId, AttemptPurpose>,
    safe_noted: &mut bool,
) {
    match entry.body {
        EntryBody::RunStarted { .. } => *safe_noted = false,
        EntryBody::EventConsumed {
            event:
                Event {
                    body: EventBody::Reminder { text, .. },
                    ..
                },
        } => println!("⏰ {text}"),
        EntryBody::EventConsumed {
            event:
                Event {
                    body: EventBody::PluginRolledBack { text, .. },
                    ..
                },
        } => eprintln!("! {text}"),
        EntryBody::EventConsumed {
            event:
                Event {
                    body: EventBody::BackgroundCommandEnded(ended),
                    ..
                },
        } => println!("⏹ {} {}", ended.command.line, ended.end),
        EntryBody::RoundStarted {
            safe_mode: true, ..
        } if !*safe_noted => {
            println!("(safe mode)");
            *safe_noted = true;
        }
        EntryBody::AttemptStarted {
            attempt, purpose, ..
        } => {
            purposes.insert(attempt, purpose);
        }
        EntryBody::AttemptSettled {
            attempt, result, ..
        } => {
            let purpose = purposes.remove(&attempt);
            match result {
                AttemptResult::Completed { message, .. }
                    if purpose == Some(AttemptPurpose::Reply) =>
                {
                    let text = message.joined_text();
                    if !text.is_empty() {
                        println!("{text}");
                    }
                }
                AttemptResult::Failed { failure } => eprintln!(
                    "! model request failed: {}: {}",
                    failure.code, failure.message
                ),
                AttemptResult::Overflow { overflow } => eprintln!(
                    "! the service turned the request away as too large: {}",
                    overflow.message
                ),
                _ => {}
            }
        }
        EntryBody::ToolCallStarted { tool, executor, .. } => match executor {
            Executor::Local { .. } => println!("  → {tool}"),
            Executor::Remote { node } => println!("  → {tool} on {}", node.name),
        },
        EntryBody::ToolCallSettled { result, action, .. } => settled(paths, &result, action),
        EntryBody::NodeIntroduced {
            introduction: Introduction { description, .. },
        } => println!("  (told what {} is like)", description.node.name),
        EntryBody::RoundEnded {
            end: RoundEnd::ReplySkipped,
            ..
        } => println!("  (reply skipped)"),
        EntryBody::Compacted { .. } => println!("  (context compacted)"),
        EntryBody::RoamStarted { to, .. } => println!("  (leaving for {})", to.name),
        EntryBody::RoamFailed {
            from, to, failure, ..
        } => eprintln!("! {}", stayed(session, &from.name, &to.name, &failure)),
        EntryBody::HolderChanged {
            to,
            cause: ArrivalCause::Takeover { .. },
            ..
        } => println!("  (taken over on {})", to.name),
        EntryBody::HolderChanged { to, .. } => println!("  (on {} from here on)", to.name),
        EntryBody::RunEnded { end, .. } if end.answers() => eprintln!("! Run {end}."),
        _ => {}
    }
}

/// What a call came to, what else it did, and what it sent the owner.
fn settled(paths: &Paths, result: &StoredOutcome, action: Option<CallAction>) {
    match &result.outcome {
        Settlement::Ok => println!("  ← ok"),
        Settlement::Failed { failure } => println!("  ← failed: {}", failure.code),
        Settlement::Unknown { failure } => println!("  ← unknown: {}", failure.code),
    }
    match action {
        Some(CallAction::Delegated(delegated)) => {
            println!("  ↪ delegated to {}", delegated.target.session().name);
        }
        Some(CallAction::Roam { to }) => println!("  ↪ going to {}", to.name),
        Some(CallAction::Schedule(_)) | None => {}
    }
    if let Some(background) = &result.background {
        println!("  ↪ goes on in the background: {}", background.line);
    }
    if let Some(outgoing) = &result.outgoing {
        println!("{}", outgoing_text(paths, outgoing));
    }
}

fn outgoing_text(paths: &Paths, outgoing: &Outgoing) -> String {
    let mut text = outgoing.text.clone();
    if let Some(file) = &outgoing.file {
        if !text.is_empty() {
            text.push('\n');
        }
        let path = enco_host::blob_path(&paths.blobs(), &file.content);
        text.push_str(&format!(
            "📎 {} ({} bytes): {}",
            file.name,
            file.size,
            path.display()
        ));
    }
    text
}
