//! `enco send --wait`: sending an input, and what became of it, read from the Session's Log.
use crate::{
    client::Client,
    output::show_note,
    paths::Paths,
    protocol::{FullNodeCommand, ServerMessage},
};
use anyhow::{Context, Result, bail};
use enco_core::{EntryBody, EventBody, EventId, NodeRef, RunEnd, RunId, SessionName};
use serde_json::{Value, json};

/// Send an input, and wait for its outcome in the Log: the end of the Run that consumed it, or the
/// halt or backtrack that superseded it before any Run did.
///
/// There is none when another node took the Session over before it had one; the answer then says
/// where the Session is.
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
    let event_id = EventId::new();
    // The daemon replies before it reads on in the Log, so what became of the input comes after.
    let mut sent = client
        .request(FullNodeCommand::Send {
            session,
            text,
            files,
            event_id,
            subscribe: true,
        })
        .await?;
    show_note(&sent);
    if sent["holder"]["removed"] == true {
        return Ok(sent);
    }
    let mut input = Input::new(event_id);
    let outcome = loop {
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
        if let Some(outcome) = input.step(&entry.body) {
            break outcome;
        }
    };
    match outcome {
        InputOutcome::Ended { run, end } => {
            sent["run"] = serde_json::to_value(run)?;
            sent["end"] = serde_json::to_value(end)?;
        }
        InputOutcome::Superseded { by } => sent["superseded_by"] = serde_json::to_value(by)?,
        InputOutcome::TakenOver { on } => {
            let session: SessionName = serde_json::from_value(sent["session"].clone())?;
            let on = on.name;
            sent["holder"] = json!({ "name": on, "removed": false });
            sent["note"] =
                format!("`{session}` was taken over on `{on}` before this had an outcome.").into();
            show_note(&sent);
        }
    }
    Ok(sent)
}

/// How far an input has come.
#[derive(Clone, Copy)]
enum Stage {
    /// It waits in an Inbox.
    Sent,
    /// The Session took it, and whether a Run did comes next in the Log.
    Taken,
    /// This Run took it.
    InRun(RunId),
}

/// What became of an input.
#[derive(Debug, PartialEq)]
enum InputOutcome {
    /// The Run that took it ended.
    Ended { run: RunId, end: RunEnd },
    /// A halt or a backtrack superseded it before any Run took it.
    Superseded { by: EventBody },
    /// The Session was taken over at this node before any of that, and its Log has no more of the
    /// input.
    TakenOver { on: NodeRef },
}

/// An input, followed through its Session's Log.
struct Input {
    event: EventId,
    stage: Stage,
}

impl Input {
    fn new(event: EventId) -> Self {
        Self {
            event,
            stage: Stage::Sent,
        }
    }

    /// Read the next entry of the Log: what became of the input; none while that is not known.
    ///
    /// Only the end of its own Run is its outcome. Where the Session is taken over, a Run from
    /// before is ended first.
    fn step(&mut self, entry: &EntryBody) -> Option<InputOutcome> {
        if let Stage::Sent = self.stage {
            if entry.consumed().is_some_and(|event| event.id == self.event) {
                self.stage = Stage::Taken;
            }
            return None;
        }
        if let Some(on) = entry.taken_over_at() {
            return Some(InputOutcome::TakenOver { on: on.clone() });
        }
        match (self.stage, entry) {
            // Such a command is consumed between Runs, with the inputs before it.
            (Stage::Taken, EntryBody::EventConsumed { event })
                if event.body.supersedes_inputs() =>
            {
                let by = event.body.clone();
                Some(InputOutcome::Superseded { by })
            }
            // A Round that takes inputs starts right after them.
            (Stage::Taken, EntryBody::RoundStarted { run, .. }) => {
                self.stage = Stage::InRun(*run);
                None
            }
            (Stage::InRun(own), EntryBody::RunEnded { run, end }) if own == *run => {
                let (run, end) = (own, end.clone());
                Some(InputOutcome::Ended { run, end })
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use enco_core::*;

    fn consumed(id: EventId, body: EventBody) -> EntryBody {
        EntryBody::EventConsumed {
            event: Event {
                id,
                session: SessionId::new(),
                source: EventSource::Cli,
                body,
                received_at: Utc::now(),
            },
        }
    }

    /// The outcome of an input is that of the Run that took it, though an earlier one is ended
    /// after it in the Log, as it is where the Session was taken over.
    #[test]
    fn the_log_tells_what_became_of_an_input_and_not_of_another() {
        let sent = EventId::new();
        let message = |id: EventId| {
            let text = Outgoing {
                text: "go on".into(),
                file: None,
            };
            consumed(id, EventBody::SessionMessage(text))
        };
        let [before, own] = [RunId::new(), RunId::new()];
        let vps = NodeRef {
            id: NodeId::new(),
            name: "vps".parse().unwrap(),
        };
        let started = |run| EntryBody::RoundStarted {
            run,
            round: RoundId::new(),
            safe_mode: false,
            working_dir: WorkingDir::new(vps.id, "/work".into()).unwrap(),
        };
        let ended = |run, end| EntryBody::RunEnded { run, end };
        let taken_over = EntryBody::HolderChanged {
            from: vps.clone(),
            to: vps.clone(),
            cause: ArrivalCause::Takeover {
                holder: vps.clone(),
                removed: false,
            },
            working_dir: WorkingDir::new(vps.id, "/work".into()).unwrap(),
        };
        let back = EventBody::Backtrack { to: None };
        let interrupted = |run| ended(run, RunEnd::Interrupted);
        for (log, became) in [
            (
                vec![
                    message(EventId::new()),
                    started(before),
                    ended(before, RunEnd::Completed),
                    message(sent),
                    started(own),
                    started(own),
                    ended(own, RunEnd::Completed),
                ],
                InputOutcome::Ended {
                    run: own,
                    end: RunEnd::Completed,
                },
            ),
            (
                vec![message(sent), consumed(EventId::new(), back.clone())],
                InputOutcome::Superseded { by: back },
            ),
            // Its Run is only where the tree was before, or came along and is cut off.
            (
                vec![
                    message(sent),
                    started(own),
                    interrupted(before),
                    taken_over.clone(),
                ],
                InputOutcome::TakenOver { on: vps.clone() },
            ),
            (
                vec![
                    message(sent),
                    started(own),
                    interrupted(own),
                    taken_over.clone(),
                ],
                InputOutcome::Ended {
                    run: own,
                    end: RunEnd::Interrupted,
                },
            ),
        ] {
            let mut input = Input::new(sent);
            let mut log = log.iter();
            assert_eq!(log.find_map(|entry| input.step(entry)), Some(became));
        }
    }
}
