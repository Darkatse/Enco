//! What each command of the local protocol does, and what its client is answered.
use crate::{
    application::Application,
    full_node::FullNode,
    protocol::{Command, FullNodeCommand, Output, ServerMessage},
};
use enco_core::*;
use enco_host::status::{OwnerAt, Waiting};
use enco_kernel::{
    Accepted, Cancellation, Kernel, KernelError, LogReader, RegistryError, RoamRequested,
    Scheduled, SessionArchived, SessionLookupError,
};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use tokio_util::sync::CancellationToken;

/// Where the owner reads what these commands answer.
const OWNER: OwnerAt = OwnerAt::CommandLine;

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
                | KernelError::NotFullNode { .. } => "bad_request",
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
    node: &FullNode,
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
    noted(node, session.id, reply).await
}

/// `reply`, the answer to whoever sent `session` an input; when the input waits on this node, with
/// the `holder` it waits for and a `note` that says so.
async fn noted(
    node: &FullNode,
    session: SessionId,
    mut reply: Value,
) -> Result<Value, CommandError> {
    if let Some(Waiting { holder, note }) = node.overview.waiting(session, Some(OWNER)).await? {
        reply["holder"] = json!(holder);
        reply["note"] = note.into();
    }
    Ok(reply)
}

/// What `command` comes to on this node.
pub(crate) async fn process(
    application: &Application,
    command: Command,
    subscription: &mut Option<LogReader>,
    stop: &CancellationToken,
) -> Result<Value, CommandError> {
    let base = application.base();
    match command {
        Command::Status { output } => match application {
            Application::Full(node) => node.status(output).await,
            Application::Witness(witness) => witness.status(output).await,
        },
        Command::Nodes { output } => crate::node::list(base, application.timezone(), output).await,
        Command::SetNode {
            output,
            declaration,
        } => crate::node::set(base, output, declaration).await,
        Command::Full(command) => match application {
            Application::Full(node) => node.process(command, subscription, stop).await,
            Application::Witness(witness) => Err(witness.only_votes().await),
        },
    }
}

impl FullNode {
    /// This node's state, as `output` asks.
    async fn status(&self, output: Output) -> Result<Value, CommandError> {
        let status = enco_host::status::Status::read(
            &self.base.host,
            &self.development,
            &self.kernel,
            &self.store,
            &self.background,
            Some(&self.channels),
        )
        .await
        .map_err(|error| CommandError {
            code: error.code(),
            message: error.to_string(),
        })?;
        Ok(render(output, &status, || status.document(None)))
    }

    /// What `command` comes to.
    #[expect(
        clippy::too_many_lines,
        reason = "one arm per protocol command, so the dispatch reads as the protocol's table"
    )]
    async fn process(
        &self,
        command: FullNodeCommand,
        subscription: &mut Option<LogReader>,
        stop: &CancellationToken,
    ) -> Result<Value, CommandError> {
        let kernel = &self.kernel;
        Ok(match command {
            FullNodeCommand::Send {
                session: name,
                text,
                files,
                event_id,
                subscribe: subscribes,
            } => {
                // Whatever is wrong with the input is found before the Session is opened, which
                // creates it when there is none.
                check_says_something(&text, &files)?;
                let stored = store_files(kernel, files).await?;
                let session = kernel.open_session(&name).await?;
                if subscribes {
                    subscribe(kernel, session.id, subscription).await?;
                }
                let accepted = kernel.submit(session.id, event_id, text, stored).await?;
                sent(self, &session, event_id, accepted).await?
            }
            FullNodeCommand::Subscribe { session: name } => {
                let session = kernel.open_session(&name).await?;
                subscribe(kernel, session.id, subscription).await?;
                json!(session.reference())
            }
            FullNodeCommand::Cancel { session: name } => {
                let session = kernel.find_session(&name).await?;
                let cancelled = match kernel.cancel(session.id).await? {
                    Cancellation::Requested => true,
                    Cancellation::NoRun => false,
                    Cancellation::Unanswered { holder } => {
                        let goes_on =
                            self.overview
                                .cancel_unanswered(session.id, &holder, Some(OWNER));
                        return Err(CommandError {
                            code: "kernel",
                            message: goes_on.await?,
                        });
                    }
                };
                json!({ "cancelled": cancelled })
            }
            FullNodeCommand::Halt { session: name } => {
                let session = kernel.find_session(&name).await?;
                let halted = kernel.halt(session.id).await?;
                let mut reply = json!({ "halted": halted });
                let waits = self
                    .overview
                    .why_halt_waits(session.id, &halted, Some(OWNER));
                if let Some(note) = waits.await? {
                    reply["note"] = note.into();
                }
                reply
            }
            FullNodeCommand::Roam {
                session: name,
                node: to,
                event_id,
            } => {
                let session = kernel.find_session(&name).await?;
                subscribe(kernel, session.id, subscription).await?;
                let RoamRequested { from, to } = kernel.roam(&session, &to, event_id).await?;
                let asked = json!({ "session": session.name, "from": from, "to": to });
                noted(self, session.id, asked).await?
            }
            FullNodeCommand::Takeover { session: None } => {
                let holders = kernel.takeover_candidates().await?;
                let listing = self.overview.takeover_candidates(&holders, OWNER);
                listing.into()
            }
            FullNodeCommand::Takeover {
                session: Some(name),
            } => {
                let (root, came_to) = kernel.take_over(CommandId::new(), &name).await?;
                self.overview.takeover(&root.name, &came_to).into()
            }
            FullNodeCommand::Archive { session: name } => {
                json!({ "archived": kernel.archive(&name).await? })
            }
            FullNodeCommand::Backtrack {
                session: name,
                to,
                event_id,
            } => {
                let session = kernel.find_session(&name).await?;
                let accepted = kernel.backtrack(session.id, event_id, Some(to)).await?;
                sent(self, &session, event_id, accepted).await?
            }
            FullNodeCommand::Schedules {} => json!(
                kernel
                    .schedules(None)
                    .await?
                    .into_iter()
                    .map(Scheduled::into_json)
                    .collect::<Vec<_>>()
            ),
            FullNodeCommand::CancelSchedule { schedule_id } => {
                // No reminder follows once the node that holds the Session has it; the Session
                // records it at its next Round.
                let owner = kernel.cancel_schedule(schedule_id).await?;
                let cancelled = json!({ "cancelled": owner.is_some() });
                match owner {
                    Some(session) => noted(self, session, cancelled).await?,
                    None => cancelled,
                }
            }
            FullNodeCommand::Memories {} => {
                let listed = self.memories.list().await;
                json!(listed.map_err(|error| CommandError {
                    code: "memory",
                    message: error.to_string(),
                })?)
            }
            FullNodeCommand::ForgetMemory { memory_id } => {
                let command = CommandId::new();
                let forgotten = self.memories.forget(command, memory_id).await;
                json!({ "forgotten": forgotten.map_err(KernelError::from)? })
            }
            FullNodeCommand::Sessions { archived } => {
                let mut sessions = kernel.sessions().await?;
                sessions.retain(|status| status.session.archived_at.is_some() == archived);
                json!(sessions)
            }
            FullNodeCommand::Log {
                session: name,
                after,
            } => {
                let session = kernel.find_session(&name).await?;
                json!(kernel.log(session.id, after).await?)
            }
            FullNodeCommand::Apply { reason, output } => {
                let applied = self
                    .development
                    .apply(kernel.registry(), Initiator::Owner { reason }, stop)
                    .await
                    .map_err(development_error)?;
                render(output, &applied, || applied.document(None))
            }
            FullNodeCommand::History { query, output } => {
                let history = self
                    .development
                    .history(kernel.registry(), query, stop)
                    .await
                    .map_err(development_error)?;
                render(output, &history, || history.document(None))
            }
            FullNodeCommand::Rewind { arguments, output } => {
                let rewound = self
                    .development
                    .rewind(kernel.registry(), arguments, stop)
                    .await
                    .map_err(development_error)?;
                render(output, &rewound, || rewound.document(None))
            }
            FullNodeCommand::Rollback {} => json!(kernel.registry().rollback().await?),
            FullNodeCommand::PluginScaffold { name } => {
                json!({ "files": self.development.scaffold(kernel.registry(), &name).await.map_err(development_error)? })
            }
            FullNodeCommand::PluginRename {
                name,
                to,
                reason,
                output,
            } => {
                let registered = self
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
            FullNodeCommand::Inspect {
                session: name,
                attempt_id,
            } => {
                let session = kernel.find_session(&name).await?;
                json!(kernel.inspect(session.id, attempt_id).await?)
            }
            FullNodeCommand::SetWorkingDir {
                session: name,
                path,
                cwd,
            } => {
                let session = kernel.find_session(&name).await?;
                let this_node = self.store.member().node;
                let path = directory(&session, this_node, &cwd, &path)?;
                let working_dir = kernel.set_working_dir(session.id, path).await?;
                // Accepted as a command: it applies from the next Round, at once while idle.
                let set = json!({ "working_dir": working_dir, "takes_effect": "next_round" });
                noted(self, session.id, set).await?
            }
            FullNodeCommand::SetProfile {
                session: name,
                profile,
            } => {
                let session = kernel.find_session(&name).await?;
                kernel.set_profile(session.id, &profile).await?;
                let set = json!({ "profile": profile, "takes_effect": "next_round" });
                noted(self, session.id, set).await?
            }
            FullNodeCommand::SafeMode { enabled } => {
                kernel.set_safe_mode(enabled).await?;
                json!({ "enabled": enabled })
            }
            FullNodeCommand::SetSecret { name, value, scope } => {
                crate::secret::set(self, name, value, scope).await?
            }
            FullNodeCommand::RemoveSecret { name, scope } => {
                crate::secret::remove(self, name, scope).await?
            }
            FullNodeCommand::Secrets { output } => crate::secret::list(self, output),
            FullNodeCommand::Invite {} => self
                .membership
                .issue_ticket()
                .await
                .map(|issued| json!(issued))
                .map_err(|error| CommandError {
                    code: "ticket",
                    message: error.to_string(),
                })?,
            FullNodeCommand::SetVoters { output, names } => {
                crate::node::set_voters(self, output, &names).await?
            }
            FullNodeCommand::RemoveNode { output, name } => {
                crate::node::remove(self, output, name).await?
            }
        })
    }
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
