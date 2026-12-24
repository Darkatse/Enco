use crate::{
    compose_root,
    paths::Paths,
    protocol::{Command, Output, Request, ServerMessage},
};
use anyhow::{Context, Result, bail};
use enco_core::*;
use enco_kernel::{
    Accepted, KernelError, RegistryError, Scheduled, SessionArchived, SessionLookupError,
};
use serde_json::{Value, json};
use std::{os::unix::fs::PermissionsExt, sync::Arc};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::{UnixListener, UnixStream, unix::OwnedWriteHalf},
    sync::broadcast,
    task::JoinSet,
};
use tokio_util::sync::CancellationToken;

pub(crate) async fn serve(paths: Paths) -> Result<()> {
    // Hold the same file through startup, shutdown and socket removal. Never unlink it.
    let lock = tokio::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(paths.lock())
        .await
        .context("open node lock; run `enco init` first")?
        .into_std()
        .await;
    match lock.try_lock() {
        Ok(()) => {}
        Err(std::fs::TryLockError::WouldBlock) => bail!("enco serve is already running"),
        Err(error) => return Err(error).context("lock node"),
    }
    if let Err(error) = tokio::fs::remove_file(paths.socket()).await
        && error.kind() != std::io::ErrorKind::NotFound
    {
        return Err(error).context("remove stale local socket");
    }
    let listener =
        UnixListener::bind(paths.socket()).context("bind local socket; run `enco init` first")?;
    tokio::fs::set_permissions(paths.socket(), std::fs::Permissions::from_mode(0o600)).await?;
    let result = run(listener, &paths).await;
    let _ = tokio::fs::remove_file(paths.socket()).await;
    result
}

async fn run(listener: UnixListener, paths: &Paths) -> Result<()> {
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    let application = compose_root::compose(paths).await?;
    let stop = CancellationToken::new();
    let mut connections = JoinSet::new();
    tracing::info!(socket = %paths.socket().display(), "Enco ready");
    let accept_result: Result<()> = loop {
        tokio::select! {
            result = listener.accept() => {
                let (stream, _) = match result {
                    Ok(accepted) => accepted,
                    Err(error) => break Err(error.into()),
                };
                let application = application.clone();
                let stop = stop.clone();
                connections.spawn(async move {
                    if let Err(error) = connection(stream, application, stop).await {
                        tracing::debug!(%error, "local connection ended");
                    }
                });
            }
            _ = tokio::signal::ctrl_c() => break Ok(()),
            _ = terminate.recv() => break Ok(()),
            // Starting again is refused for the same reason, in the same words.
            () = application.store.removed() => {
                break Err(crate::home::guided(enco_host::OpenStoreError::Removed.into()));
            }
            Some(result) = connections.join_next() => {
                if let Err(error) = result {
                    tracing::warn!(%error, "connection task failed");
                }
            }
        }
    };

    // All exits after startup stop accepting work and await the existing owners.
    drop(listener);
    stop.cancel();
    let drained = async { while connections.join_next().await.is_some() {} };
    let shutdown = application.shutdown(drained).await;
    accept_result?;
    shutdown
}

struct Subscription {
    session: String,
    entries: broadcast::Receiver<Entry>,
}

async fn connection(
    stream: UnixStream,
    application: Arc<compose_root::Application>,
    stop: CancellationToken,
) -> Result<()> {
    let (reader, mut writer) = stream.into_split();
    let mut lines = BufReader::new(reader).lines();
    let mut subscription: Option<Subscription> = None;
    loop {
        let event = async {
            match &mut subscription {
                Some(s) => s.entries.recv().await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            biased;
            _ = stop.cancelled() => return Ok(()),
            line = lines.next_line() => {
                let Some(line) = line? else { return Ok(()); };
                let response = respond(&application, &line, &mut subscription, &stop).await;
                send(&mut writer, &response, &stop).await?;
            }
            entry = event => {
                let message = match entry {
                    Ok(entry) => ServerMessage::Entry {
                        session: subscription.as_ref()
                            .context("entry without subscription")?.session.clone(),
                        entry: Box::new(entry),
                    },
                    Err(broadcast::error::RecvError::Lagged(n)) => ServerMessage::Error {
                        id: 0,
                        code: "lagged".into(),
                        message: format!("missed {n} entries; run `enco log` to resync"),
                    },
                    Err(broadcast::error::RecvError::Closed) => return Ok(()),
                };
                send(&mut writer, &message, &stop).await?;
            }
        }
    }
}

async fn respond(
    application: &compose_root::Application,
    line: &str,
    subscription: &mut Option<Subscription>,
    stop: &CancellationToken,
) -> ServerMessage {
    let request = match serde_json::from_str::<Request>(line) {
        Ok(request) => request,
        Err(error) => {
            return ServerMessage::Error {
                id: 0,
                code: "bad_request".into(),
                message: error.to_string(),
            };
        }
    };
    match process(application, request.command, subscription, stop).await {
        Ok(data) => ServerMessage::Ok {
            id: request.id,
            data,
        },
        Err(error) => ServerMessage::Error {
            id: request.id,
            code: error.code.into(),
            message: error.message,
        },
    }
}

async fn send(
    writer: &mut OwnedWriteHalf,
    message: &ServerMessage,
    stop: &CancellationToken,
) -> Result<()> {
    let mut bytes = serde_json::to_vec(message)?;
    bytes.push(b'\n');
    tokio::select! {
        result = writer.write_all(&bytes) => { result?; Ok(()) },
        _ = stop.cancelled() => Ok(()),
    }
}

pub(crate) struct CommandError {
    pub(crate) code: &'static str,
    pub(crate) message: String,
}

impl From<KernelError> for CommandError {
    fn from(error: KernelError) -> Self {
        Self {
            code: match error {
                KernelError::UnknownSession(_)
                | KernelError::Lookup(SessionLookupError::Unknown(_)) => "unknown_session",
                KernelError::Backtrack { .. } | KernelError::Lookup(_) => "bad_request",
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

/// How the protocol reports an owner's input to `session`; an archived Session refuses it.
fn acceptance(accepted: Accepted, session: &SessionRecord) -> Result<&'static str, CommandError> {
    match accepted {
        Accepted::New => Ok("new"),
        Accepted::Duplicate => Ok("duplicate"),
        Accepted::Archived => {
            Err(KernelError::from(SessionArchived::here(session.reference())).into())
        }
        // Only an Event naming a schedule can find it inactive.
        Accepted::Inactive => Err(CommandError {
            code: "kernel",
            message: format!(
                "session {} refused an owner's input as naming an inactive schedule",
                session.name
            ),
        }),
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "one arm per protocol command, so the dispatch reads as the protocol's table"
)]
async fn process(
    application: &compose_root::Application,
    command: Command,
    subscription: &mut Option<Subscription>,
    stop: &CancellationToken,
) -> Result<Value, CommandError> {
    let kernel = &application.kernel;
    let memory_error = |error: enco_host::MemoryError| CommandError {
        code: "memory",
        message: error.to_string(),
    };
    Ok(match command {
        Command::Send {
            session: name,
            text,
            files,
            event_id,
        } => {
            let mut stored = Vec::new();
            for path in files {
                if !path.is_absolute() {
                    return Err(CommandError {
                        code: "bad_request",
                        message: format!("file path must be absolute: {}", path.display()),
                    });
                }
                let file_name = path
                    .file_name()
                    .ok_or_else(|| CommandError {
                        code: "bad_request",
                        message: format!("file path has no filename: {}", path.display()),
                    })?
                    .to_str()
                    .ok_or_else(|| CommandError {
                        code: "bad_request",
                        message: format!("filename is not UTF-8: {}", path.display()),
                    })?
                    .to_owned();
                let bytes = tokio::fs::read(&path).await.map_err(|error| CommandError {
                    code: "bad_request",
                    message: format!("{}: {error}", path.display()),
                })?;
                stored.push(
                    kernel
                        .store_attachment(file_name, &bytes)
                        .await
                        .map_err(KernelError::from)?,
                );
            }
            let session = kernel.open_session(&name).await?;
            let accepted = kernel.submit(session.id, event_id, text, stored).await?;
            let accepted = acceptance(accepted, &session)?;
            json!({ "session_id": session.id, "event_id": event_id, "accepted": accepted })
        }
        Command::Subscribe { session: name } => {
            if subscription.is_some() {
                return Err(CommandError {
                    code: "already_subscribed",
                    message: "one Session subscription per connection".into(),
                });
            }
            let session = kernel.open_session(&name).await?;
            *subscription = Some(Subscription {
                session: name,
                entries: kernel.subscribe(session.id).await?,
            });
            json!({ "session_id": session.id })
        }
        Command::Cancel { session: name } => {
            let session = kernel.find_session(&name).await?;
            json!({ "cancelled": kernel.cancel(session.id)? })
        }
        Command::Halt { session: name } => {
            let session = kernel.find_session(&name).await?;
            json!({ "halted": kernel.halt(session.id, EventSource::Cli).await? })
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
            let accepted = acceptance(accepted, &session)?;
            json!({ "session_id": session.id, "event_id": event_id, "accepted": accepted })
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
            // No reminder follows once it is accepted; the Session records it at its next Round.
            json!({ "cancelled": kernel.cancel_schedule(schedule_id).await? })
        }
        Command::Memories {} => json!(application.memories.list().await.map_err(memory_error)?),
        Command::ForgetMemory { memory_id } => {
            let forgotten = application
                .memories
                .forget(memory_id)
                .await
                .map_err(memory_error)?;
            json!({ "forgotten": forgotten })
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
            render(output, &status, || status.document())
        }
        Command::Sessions { archived } => {
            let mut sessions = kernel.sessions().await?;
            sessions.retain(|session| session.archived() == archived);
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
            render(output, &applied, || applied.document())
        }
        Command::History { query, output } => {
            let history = application
                .development
                .history(kernel.registry(), query, stop)
                .await
                .map_err(development_error)?;
            render(output, &history, || history.document())
        }
        Command::Rewind { arguments, output } => {
            let rewound = application
                .development
                .rewind(kernel.registry(), arguments, stop)
                .await
                .map_err(development_error)?;
            render(output, &rewound, || rewound.document())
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
                enco_host::status::registration_document(&registered)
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
        } => {
            let session = kernel.find_session(&name).await?;
            let working_dir = kernel.set_working_dir(session.id, path).await?;
            // Accepted as a command: it applies from the next Round, at once while idle.
            json!({ "working_dir": working_dir, "takes_effect": "next_round" })
        }
        Command::SetProfile {
            session: name,
            profile,
        } => {
            let session = kernel.find_session(&name).await?;
            kernel.set_profile(session.id, &profile).await?;
            json!({ "profile": profile, "takes_effect": "next_round" })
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
