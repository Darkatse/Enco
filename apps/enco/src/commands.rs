//! What each command of the local protocol does, and what its client is answered.
use crate::{
    compose_root,
    protocol::{Command, Output, ServerMessage},
};
use enco_core::*;
use enco_host::status::Waiting;
use enco_kernel::{
    Accepted, Kernel, KernelError, LogReader, Place, RegistryError, RoamRequested, Scheduled,
    SessionArchived, SessionLookupError,
};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use tokio_util::sync::CancellationToken;

/// Why a command failed, as the client is told.
pub(crate) struct CommandError {
    pub(crate) code: &'static str,
    pub(crate) message: String,
}

impl CommandError {
    /// What the client is told, in reply to the request `id`; zero when it replies to none.
    pub(crate) fn reply(self, id: u64) -> ServerMessage {
        ServerMessage::Error {
            id,
            code: self.code.into(),
            message: self.message,
        }
    }
}

impl From<KernelError> for CommandError {
    fn from(error: KernelError) -> Self {
        Self {
            code: match error {
                KernelError::UnknownSession(_)
                | KernelError::SessionGone(_)
                | KernelError::Lookup(SessionLookupError::Unknown(_)) => "unknown_session",
                KernelError::Backtrack { .. }
                | KernelError::Lookup(_)
                | KernelError::NotARoot { .. }
                | KernelError::HolderConnected { .. }
                | KernelError::TakenElsewhere { .. }
                | KernelError::UnknownNode { .. } => "bad_request",
                _ => "kernel",
            },
            message: error.to_string(),
        }
    }
}

impl From<RegistryError> for CommandError {
    fn from(error: RegistryError) -> Self {
        Self {
            code: "kernel",
            message: error.to_string(),
        }
    }
}

/// Refuse an input with neither words nor files: in the conversation it would leave the model with
/// nothing to read.
fn check_says_something(text: &str, files: &[PathBuf]) -> Result<(), CommandError> {
    if text.trim().is_empty() && files.is_empty() {
        return Err(CommandError {
            code: "bad_request",
            message: "nothing to send: write something or attach a file".into(),
        });
    }
    Ok(())
}

/// Store the files at `paths`, which the owner attaches to an input.
async fn store_files(
    kernel: &Kernel,
    paths: Vec<PathBuf>,
) -> Result<Vec<Attachment>, CommandError> {
    let mut stored = Vec::new();
    for path in paths {
        let refused = |reason: &str| CommandError {
            code: "bad_request",
            message: format!("{reason}: {}", path.display()),
        };
        if !path.is_absolute() {
            return Err(refused("file path must be absolute"));
        }
        let name = path
            .file_name()
            .ok_or_else(|| refused("file path has no filename"))?
            .to_str()
            .ok_or_else(|| refused("filename is not UTF-8"))?
            .to_owned();
        let bytes = tokio::fs::read(&path).await.map_err(|error| CommandError {
            code: "bad_request",
            message: format!("{}: {error}", path.display()),
        })?;
        let attachment = kernel.store_attachment(name, &bytes).await;
        stored.push(attachment.map_err(KernelError::from)?);
    }
    Ok(stored)
}

/// The directory `path` names for `session`: a relative one starts in `cwd`, where the owner gave
/// the command on `this_node`, and names nothing on another node.
fn directory(
    session: &SessionRecord,
    this_node: NodeId,
    cwd: &Path,
    path: &Path,
) -> Result<PathBuf, CommandError> {
    let refused = |message| CommandError {
        code: "bad_request",
        message,
    };
    if path.is_relative() && session.binding.node != this_node {
        return Err(refused(format!(
            "session {} is on another node: give an absolute path there, not {}",
            session.name,
            path.display()
        )));
    }
    std::path::absolute(cwd.join(path))
        .map_err(|error| refused(format!("{}: {error}", path.display())))
}

/// Have the connection hear what `session` commits from now on; it hears of one Session at most.
async fn subscribe(
    kernel: &Kernel,
    session: SessionId,
    subscription: &mut Option<LogReader>,
) -> Result<(), CommandError> {
    if subscription.is_some() {
        return Err(CommandError {
            code: "already_subscribed",
            message: "one Session subscription per connection".into(),
        });
    }
    *subscription = Some(kernel.subscribe(session).await?);
    Ok(())
}

/// The answer to the owner, whose input `event_id` for `session` was `accepted`; an archived
/// Session refuses it.
async fn sent(
    application: &compose_root::Application,
    session: &SessionRecord,
    event_id: EventId,
    accepted: Accepted,
) -> Result<Value, CommandError> {
    if accepted.refused() {
        return Err(KernelError::from(SessionArchived::here(session.reference())).into());
    }
    let accepted = if accepted == Accepted::New {
        "new"
    } else {
        "duplicate"
    };
    let reply = json!({
        "session": session.name,
        "session_id": session.id,
        "event_id": event_id,
        "accepted": accepted,
    });
    noted(application, session.id, reply).await
}

/// `reply`, the answer to whoever sent `session` an input; when the input waits on this node, with
/// the `holder` it waits for and a `note` that says so.
async fn noted(
    application: &compose_root::Application,
    session: SessionId,
    mut reply: Value,
) -> Result<Value, CommandError> {
    if let Some(Waiting { holder, note }) = application.overview.waiting(session).await? {
        reply["holder"] = json!(holder);
        reply["note"] = note.into();
    }
    Ok(reply)
}

#[expect(
    clippy::too_many_lines,
    reason = "one arm per protocol command, so the dispatch reads as the protocol's table"
)]
pub(crate) async fn process(
    application: &compose_root::Application,
    command: Command,
    subscription: &mut Option<LogReader>,
    stop: &CancellationToken,
) -> Result<Value, CommandError> {
    let kernel = &application.kernel;
    Ok(match command {
        Command::Send {
            session: name,
            text,
            files,
            event_id,
            subscribe: subscribes,
        } => {
            // Whatever is wrong with the input is found before the Session is opened, which creates
            // it when there is none.
            check_says_something(&text, &files)?;
            let stored = store_files(kernel, files).await?;
            let session = kernel.open_session(&name).await?;
            if subscribes {
                subscribe(kernel, session.id, subscription).await?;
            }
            let accepted = kernel.submit(session.id, event_id, text, stored).await?;
            sent(application, &session, event_id, accepted).await?
        }
        Command::Subscribe { session: name } => {
            let session = kernel.open_session(&name).await?;
            subscribe(kernel, session.id, subscription).await?;
            json!(session.reference())
        }
        Command::Cancel { session: name } => {
            let session = kernel.find_session(&name).await?;
            json!({ "cancelled": kernel.cancel(session.id).await? })
        }
        Command::Halt { session: name } => {
            let session = kernel.find_session(&name).await?;
            let halted = kernel.halt(session.id).await?;
            let mut reply = json!({ "halted": halted });
            if let Place::Elsewhere(elsewhere) = &halted {
                let overview = &application.overview;
                let note = overview.halted_elsewhere(session.id, &elsewhere.holder);
                reply["note"] = note.await?.into();
            }
            reply
        }
        Command::Roam {
            session: name,
            node,
            event_id,
        } => {
            let session = kernel.find_session(&name).await?;
            subscribe(kernel, session.id, subscription).await?;
            let RoamRequested { from, to } = kernel.roam(&session, &node, event_id).await?;
            let asked = json!({ "session": session.name, "from": from, "to": to });
            noted(application, session.id, asked).await?
        }
        Command::Takeover {
            session: name,
            confirm,
        } => {
            let (root, came_to) = kernel.take_over(&name, confirm).await?;
            let timezone = kernel.registry().view().config.kernel.timezone;
            let overview = &application.overview;
            overview.takeover(&root.name, &came_to, timezone).into()
        }
        Command::Archive { session: name } => {
            json!({ "archived": kernel.archive(&name).await? })
        }
        Command::Backtrack {
            session: name,
            to,
            event_id,
        } => {
            let session = kernel.find_session(&name).await?;
            let accepted = kernel.backtrack(session.id, event_id, Some(to)).await?;
            sent(application, &session, event_id, accepted).await?
        }
        Command::Schedules {} => json!(
            kernel
                .schedules(None)
                .await?
                .into_iter()
                .map(Scheduled::into_json)
                .collect::<Vec<_>>()
        ),
        Command::CancelSchedule { schedule_id } => {
            // No reminder follows once the node that holds the Session has it; the Session records
            // it at its next Round.
            let owner = kernel.cancel_schedule(schedule_id).await?;
            let cancelled = json!({ "cancelled": owner.is_some() });
            match owner {
                Some(session) => noted(application, session, cancelled).await?,
                None => cancelled,
            }
        }
        Command::Memories {} => {
            let listed = application.memories.list().await;
            json!(listed.map_err(|error| CommandError {
                code: "memory",
                message: error.to_string(),
            })?)
        }
        Command::ForgetMemory { memory_id } => {
            let command = CommandId::new();
            let forgotten = application.memories.forget(command, memory_id).await;
            json!({ "forgotten": forgotten.map_err(KernelError::from)? })
        }
        Command::Status { output } => {
            let status = enco_host::status::Status::read(
                &application.build,
                &application.paths.home,
                &application.development,
                &application.kernel,
                &application.store,
                Some(&application.channels),
            )
            .await
            .map_err(|error| CommandError {
                code: error.code(),
                message: error.to_string(),
            })?;
            render(output, &status, || status.document(None))
        }
        Command::Sessions { archived } => {
            let mut sessions = kernel.sessions().await?;
            sessions.retain(|status| status.session.archived_at.is_some() == archived);
            json!(sessions)
        }
        Command::Log {
            session: name,
            after,
        } => {
            let session = kernel.find_session(&name).await?;
            json!(kernel.log(session.id, after).await?)
        }
        Command::Apply { reason, output } => {
            let applied = application
                .development
                .apply(kernel.registry(), Initiator::Owner { reason }, stop)
                .await
                .map_err(development_error)?;
            render(output, &applied, || applied.document(None))
        }
        Command::History { query, output } => {
            let history = application
                .development
                .history(kernel.registry(), query, stop)
                .await
                .map_err(development_error)?;
            render(output, &history, || history.document(None))
        }
        Command::Rewind { arguments, output } => {
            let rewound = application
                .development
                .rewind(kernel.registry(), arguments, stop)
                .await
                .map_err(development_error)?;
            render(output, &rewound, || rewound.document(None))
        }
        Command::Rollback {} => json!(kernel.registry().rollback().await?),
        Command::PluginScaffold { name } => {
            json!({ "files": application.development.scaffold(kernel.registry(), &name).await.map_err(development_error)? })
        }
        Command::PluginRename {
            name,
            to,
            reason,
            output,
        } => {
            let registered = application
                .development
                .rename(
                    kernel.registry(),
                    &name,
                    &to,
                    Initiator::Owner { reason },
                    stop,
                )
                .await
                .map_err(development_error)?;
            render(output, &registered, || {
                enco_host::status::registration_document(&registered, None)
            })
        }
        Command::Inspect {
            session: name,
            attempt_id,
        } => {
            let session = kernel.find_session(&name).await?;
            json!(kernel.inspect(session.id, attempt_id).await?)
        }
        Command::SetWorkingDir {
            session: name,
            path,
            cwd,
        } => {
            let session = kernel.find_session(&name).await?;
            let this_node = application.store.member().node;
            let path = directory(&session, this_node, &cwd, &path)?;
            let working_dir = kernel.set_working_dir(session.id, path).await?;
            // Accepted as a command: it applies from the next Round, at once while idle.
            let set = json!({ "working_dir": working_dir, "takes_effect": "next_round" });
            noted(application, session.id, set).await?
        }
        Command::SetProfile {
            session: name,
            profile,
        } => {
            let session = kernel.find_session(&name).await?;
            kernel.set_profile(session.id, &profile).await?;
            let set = json!({ "profile": profile, "takes_effect": "next_round" });
            noted(application, session.id, set).await?
        }
        Command::SafeMode { enabled } => {
            kernel.set_safe_mode(enabled).await?;
            json!({ "enabled": enabled })
        }
        Command::SetSecret { name, value, scope } => {
            crate::secret::set(application, name, value, scope).await?
        }
        Command::RemoveSecret { name, scope } => {
            crate::secret::remove(application, name, scope).await?
        }
        Command::Secrets { output } => crate::secret::list(application, output),
        Command::Invite {} => application
            .membership
            .issue_ticket()
            .await
            .map(|issued| json!(issued))
            .map_err(|error| CommandError {
                code: "ticket",
                message: error.to_string(),
            })?,
        Command::Nodes { output } => crate::node::list(application, output).await?,
        Command::RemoveNode { output, name } => {
            crate::node::remove(application, output, name).await?
        }
        Command::SetNode {
            output,
            addresses,
            relay,
        } => crate::node::set(application, output, addresses, relay).await?,
    })
}

fn development_error(failed: Box<enco_host::development::Failed>) -> CommandError {
    CommandError {
        code: failed.code(),
        message: failed.to_string(),
    }
}

pub(crate) fn render(
    output: Output,
    facts: &impl serde::Serialize,
    document: impl FnOnce() -> String,
) -> serde_json::Value {
    match output {
        Output::Json => serde_json::json!(facts),
        Output::Document => document().into(),
    }
}
