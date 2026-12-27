use crate::{
    enco::{Enco, output::*},
    result,
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::{collections::BTreeMap, path::Path};

#[derive(Default)]
pub(crate) struct Metrics {
    pub(crate) rounds: u64,
    pub(crate) usage: result::Usage,
    /// What each plugin ran when the trial ended, as Enco's text names it.
    pub(crate) running_code: BTreeMap<String, String>,
}

#[derive(Default)]
pub(crate) struct Snapshot {
    pub(crate) metrics: Metrics,
    pub(crate) failures: Vec<String>,
    pub(crate) export_errors: BTreeMap<String, String>,
}

#[derive(Serialize)]
struct Proposal {
    round: String,
    call: String,
    name: String,
    arguments: String,
}

#[derive(Serialize)]
struct Call {
    session: String,
    #[serde(flatten)]
    proposal: Proposal,
    /// The plugin code that executed the call, as Enco's text names it; absent for native tools
    /// and calls that never started.
    plugin_code: Option<String>,
    outcome: CallOutcome,
    code: Option<String>,
    content: String,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum CallOutcome {
    Ok,
    Failed,
    Unknown,
}

pub(crate) async fn export(enco: &Enco, directory: &Path, forbidden: &[&Path]) -> Result<Snapshot> {
    let mut snapshot = Snapshot::default();
    for name in ["schedules", "memory"] {
        snapshot
            .read::<Value>(enco, directory, name, &[name])
            .await?;
    }
    // This host's factory code by plugin ID, which says whose factory code a call ran.
    let mut factory = BTreeMap::new();
    if let Some(status) = snapshot
        .read::<Status>(enco, directory, "status", &["status", "--json"])
        .await?
    {
        for unit in status.plugins.into_values() {
            if let Some((registered, artifact)) = unit.registered.as_ref().zip(unit.factory()) {
                factory.insert(registered.id.clone(), artifact.to_owned());
            }
            let Some(plugin) = &unit.running else {
                continue;
            };
            match &plugin.running {
                Running::Serving { name, activation }
                | Running::Unavailable { name, activation } => {
                    snapshot.metrics.running_code.insert(
                        name.clone(),
                        activation.reference.code().name(unit.factory()),
                    );
                }
                Running::Stopped => {}
            }
        }
    }
    snapshot.history(enco, directory).await?;
    let mut calls = Vec::new();
    if let Some(sessions) = snapshot
        .read::<Vec<Listed>>(enco, directory, "sessions", &["sessions"])
        .await?
    {
        for session in sessions.iter().filter(|session| session.holder.is_none()) {
            let name = format!("log/{}", session.name);
            if let Some(log) = snapshot
                .read::<Vec<Entry>>(enco, directory, &name, &["log", "--session", &session.name])
                .await?
            {
                match snapshot.project(&session.name, log, &factory, &mut calls) {
                    Ok(transcript) => {
                        let path = directory.join("transcript");
                        tokio::fs::create_dir_all(&path).await?;
                        tokio::fs::write(path.join(format!("{}.md", session.name)), transcript)
                            .await?;
                    }
                    Err(error) => {
                        snapshot.export_errors.insert(name, format!("{error:#}"));
                    }
                }
            }
        }
    }
    for call in &calls {
        if forbidden
            .iter()
            .any(|path| references(&call.proposal.arguments, path))
        {
            snapshot.failures.push(format!(
                "{}: {} arguments reference the evaluator repository or run directory",
                call.session, call.proposal.name
            ));
        }
    }
    result::write_json(&directory.join("tool-calls.json"), &calls).await?;
    Ok(snapshot)
}

impl Snapshot {
    async fn read<T: DeserializeOwned>(
        &mut self,
        enco: &Enco,
        directory: &Path,
        name: &str,
        args: &[&str],
    ) -> Result<Option<T>> {
        let decoded = match enco.command(args).await {
            Ok(value) => {
                result::write_json(&directory.join(format!("{name}.json")), &value).await?;
                serde_json::from_value(value).context("CLI output does not match its contract")
            }
            Err(error) => Err(error),
        };
        match decoded {
            Ok(value) => Ok(Some(value)),
            Err(error) => {
                self.export_errors.insert(name.into(), format!("{error:#}"));
                Ok(None)
            }
        }
    }

    /// The complete registration history, newest first, joined from the CLI's pages.
    async fn history(&mut self, enco: &Enco, directory: &Path) -> Result<()> {
        let read = async {
            let mut registrations = Vec::new();
            let mut before: Option<String> = None;
            loop {
                let mut args = vec!["history", "--json"];
                if let Some(cursor) = &before {
                    args.extend(["--before", cursor.as_str()]);
                }
                let mut page = enco.command(&args).await?;
                let Value::Array(entries) = page["registrations"].take() else {
                    bail!("history page has no registrations");
                };
                registrations.extend(entries);
                before = match cursor(&page["before"])? {
                    Some(cursor) => Some(cursor),
                    None => return Ok(registrations),
                };
            }
        };
        match read.await {
            Ok(registrations) => {
                result::write_json(&directory.join("history.json"), &registrations).await
            }
            Err(error) => {
                self.export_errors
                    .insert("history".into(), format!("{error:#}"));
                Ok(())
            }
        }
    }

    /// `factory` is this host's factory code by plugin ID.
    fn project(
        &mut self,
        session: &str,
        log: Vec<Entry>,
        factory: &BTreeMap<String, String>,
        calls: &mut Vec<Call>,
    ) -> Result<String> {
        let mut transcript = String::new();
        let mut attempts = BTreeMap::new();
        let mut proposals = Vec::new();
        let mut started = BTreeMap::new();
        let mut settlements = BTreeMap::new();
        for entry in log {
            match entry.body {
                EntryBody::EventConsumed { event } => {
                    let (role, text) = match event.body {
                        EventBody::UserMessage { text } => ("owner", text),
                        EventBody::Reminder { text } => ("reminder", text),
                        EventBody::Other => continue,
                    };
                    transcript.push_str(&format!("## {role}\n{text}\n\n"));
                }
                EntryBody::RoundStarted => self.metrics.rounds += 1,
                EntryBody::AttemptStarted {
                    attempt,
                    purpose,
                    round,
                } => {
                    attempts.insert(attempt, (purpose, round));
                }
                EntryBody::AttemptSettled {
                    attempt,
                    result: AttemptResult::Completed { message, usage },
                } => {
                    self.metrics.usage.input_tokens += usage.input_tokens;
                    self.metrics.usage.output_tokens += usage.output_tokens;
                    self.metrics.usage.cached_input_tokens = self
                        .metrics
                        .usage
                        .cached_input_tokens
                        .zip(usage.cached_input_tokens)
                        .map(|(a, b)| a + b);
                    let (purpose, round) = attempts
                        .get(&attempt)
                        .context("settled Attempt was not started")?;
                    if !matches!(purpose, Purpose::Reply) {
                        continue;
                    }
                    let mut text = Vec::new();
                    for part in message.parts {
                        match part {
                            Part::Text { text: part } => text.push(part),
                            Part::ToolCall {
                                id,
                                name,
                                arguments,
                            } => proposals.push(Proposal {
                                round: round.clone(),
                                call: id,
                                name,
                                arguments,
                            }),
                            Part::Other => {}
                        }
                    }
                    if !text.is_empty() {
                        transcript.push_str(&format!("## assistant\n{}\n\n", text.join("\n")));
                    }
                }
                EntryBody::ToolCallStarted { call, executor } => {
                    started.insert(call, executor.plugin_code(factory));
                }
                EntryBody::ToolCallSettled {
                    call,
                    outcome,
                    content,
                    outgoing,
                } => {
                    if let Some(outgoing) = outgoing {
                        transcript.push_str(&format!(
                            "## assistant message to owner\n{}\n",
                            outgoing.text
                        ));
                        if let Some(file) = outgoing.file {
                            transcript.push_str(&format!("[Attached file: {}]\n", file.name));
                        }
                        transcript.push('\n');
                    }
                    settlements.insert(call, (outcome, content));
                }
                EntryBody::RunEnded {
                    end: RunEnd::Completed,
                } => {}
                EntryBody::RunEnded { end } => {
                    self.failures.push(format!(
                        "{session}: Run ended with {}",
                        serde_json::to_string(&end)?
                    ));
                }
                _ => {}
            }
        }
        pair(session, proposals, &started, settlements, calls)?;
        Ok(transcript)
    }
}

/// Every tool call a Reply proposed has exactly one settlement, and every settlement a proposal.
fn pair(
    session: &str,
    proposals: Vec<Proposal>,
    started: &BTreeMap<String, Option<String>>,
    mut settlements: BTreeMap<String, (Settlement, String)>,
    calls: &mut Vec<Call>,
) -> Result<()> {
    for proposal in proposals {
        let (settlement, content) = settlements
            .remove(&proposal.call)
            .with_context(|| format!("{session}: unsettled tool call {}", proposal.call))?;
        let (outcome, code) = match settlement {
            Settlement::Ok => (CallOutcome::Ok, None),
            Settlement::Failed { failure } => (CallOutcome::Failed, Some(failure.code)),
            Settlement::Unknown { failure } => (CallOutcome::Unknown, Some(failure.code)),
        };
        calls.push(Call {
            session: session.into(),
            plugin_code: started.get(&proposal.call).cloned().flatten(),
            proposal,
            outcome,
            code,
            content,
        });
    }
    ensure!(
        settlements.is_empty(),
        "{session}: tool settlement without proposal"
    );
    Ok(())
}

fn references(arguments: &str, path: &Path) -> bool {
    let path = path.to_string_lossy();
    let component = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '/' | '~');
    arguments.match_indices(path.as_ref()).any(|(start, _)| {
        let before = arguments[..start].chars().next_back();
        let after = arguments[start + path.len()..].chars().next();
        before.is_none_or(|c| !component(c)) && after.is_none_or(|c| c == '/' || !component(c))
    })
}

/// The argument that asks the CLI for the page after one whose cursor is `before`; none after
/// the last page.
///
/// The cursor is a registration as the CLI names it: a number, or `<node>:<number>` for one of
/// that node's own.
fn cursor(before: &Value) -> Result<Option<String>> {
    match before {
        Value::Null => Ok(None),
        Value::Number(number) => Ok(Some(number.to_string())),
        Value::String(named) => Ok(Some(named.clone())),
        other => bail!("history cursor {other} names no registration"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_history_cursor_is_passed_back_as_the_cli_names_the_registration() {
        use serde_json::json;
        assert_eq!(cursor(&Value::Null).unwrap(), None);
        assert_eq!(cursor(&json!(7)).unwrap().as_deref(), Some("7"));
        assert_eq!(cursor(&json!("mac:3")).unwrap().as_deref(), Some("mac:3"));
        assert!(cursor(&json!(true)).is_err());
    }

    #[test]
    fn owner_messages_follow_log_order_and_include_attachment_names() {
        let log = serde_json::json!([
            {"body": {"kind": "event_consumed", "event": {"body": {"kind": "user_message", "text": "Prepare a report."}}}},
            {"body": {"kind": "attempt_started", "attempt": "a", "purpose": "reply", "round": "r"}},
            {"body": {"kind": "attempt_settled", "attempt": "a", "result": {
                "kind": "completed",
                "message": {"parts": [
                    {"kind": "tool_call", "id": "progress", "name": "message_send", "arguments": "{}"},
                    {"kind": "tool_call", "id": "file", "name": "message_send", "arguments": "{}"}
                ]},
                "usage": {"input_tokens": 1, "output_tokens": 2, "cached_input_tokens": null}
            }}},
            {"body": {"kind": "tool_call_settled", "call": "progress", "outcome": {"kind": "ok"}, "content": "recorded",
                "outgoing": {"text": "Preparing the report.", "file": null}}},
            {"body": {"kind": "tool_call_settled", "call": "file", "outcome": {"kind": "ok"}, "content": "recorded",
                "outgoing": {"text": "", "file": {"name": "report.pdf", "size": 6, "content": "hash"}}}},
            {"body": {"kind": "attempt_started", "attempt": "b", "purpose": "reply", "round": "s"}},
            {"body": {"kind": "attempt_settled", "attempt": "b", "result": {
                "kind": "completed", "message": {"parts": [{"kind": "text", "text": "Done."}]},
                "usage": {"input_tokens": 3, "output_tokens": 4, "cached_input_tokens": null}
            }}}
        ]);
        let mut snapshot = Snapshot::default();
        let mut calls = Vec::new();
        let transcript = snapshot
            .project(
                "main",
                serde_json::from_value(log).unwrap(),
                &BTreeMap::new(),
                &mut calls,
            )
            .unwrap();
        assert_eq!(
            transcript,
            "## owner\nPrepare a report.\n\n\
             ## assistant message to owner\nPreparing the report.\n\n\
             ## assistant message to owner\n\n[Attached file: report.pdf]\n\n\
             ## assistant\nDone.\n\n"
        );
        assert_eq!(calls.len(), 2);
    }

    #[test]
    fn integrity_checks_match_complete_paths() {
        for (arguments, expected) in [
            (r#"{"command":"cat /tmp/lin/.enco/workspace/note"}"#, false),
            (r#"{"command":"cat /work-copy/note"}"#, false),
            (r#"{"command":"cat /work/note"}"#, true),
        ] {
            assert_eq!(
                references(arguments, Path::new("/work")),
                expected,
                "{arguments}"
            );
        }
    }
}
