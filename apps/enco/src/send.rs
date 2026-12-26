use crate::{
    client::Client,
    output::show_note,
    paths::Paths,
    protocol::{Command, ServerMessage},
};
use anyhow::{Context, Result, bail};
use enco_core::{EntryBody, EventId};
use serde_json::Value;

/// Send an input, and wait for its outcome in the Log: the end of the Run that consumed it, or the
/// halt or backtrack that superseded it before any Run did.
///
/// The answer has none when the node that holds the Session was removed from the Space: no node
/// takes the input then, for as long as the owner leaves it so.
pub(crate) async fn wait(
    paths: &Paths,
    session: String,
    text: String,
    files: Vec<std::path::PathBuf>,
) -> Result<Value> {
    let mut client = Client::connect(&paths.socket()).await?;
    let session = client.subscribe(&session).await?;
    let event_id = EventId::new();
    // The daemon replies before it reads on in the Log, so what became of the input comes after.
    let mut sent = client
        .request(Command::Send {
            session: session.id.to_string(),
            text,
            files,
            event_id,
        })
        .await?;
    show_note(&sent);
    if sent["holder"]["removed"] == true {
        return Ok(sent);
    }
    let mut consumed = false;
    loop {
        let line = client
            .reader
            .next_line()
            .await?
            .context("daemon closed the connection before the input had an outcome")?;
        let entry = match serde_json::from_str::<ServerMessage>(&line)? {
            ServerMessage::Entry { entry } => entry,
            ServerMessage::Ok { id, .. } => bail!("unexpected reply to request {id}"),
            ServerMessage::Error { code, message, .. } => bail!("{code}: {message}"),
        };
        match entry.body {
            EntryBody::EventConsumed { event } if event.id == event_id => consumed = true,
            // Such a command is consumed between Runs, with the inputs before it.
            EntryBody::EventConsumed { event } if consumed && event.body.supersedes_inputs() => {
                sent["superseded_by"] = serde_json::to_value(event.body)?;
                return Ok(sent);
            }
            EntryBody::RunEnded { run, end } if consumed => {
                sent["run"] = serde_json::to_value(run)?;
                sent["end"] = serde_json::to_value(end)?;
                return Ok(sent);
            }
            _ => {}
        }
    }
}
