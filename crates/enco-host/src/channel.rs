//! Connections between a messaging protocol and Sessions.
//!
//! A connection owns its routing state; adapters own only protocol interpretation.
mod connection;
mod health;
mod projection;
mod settings;
mod supervisor;
mod transport;
pub(crate) use settings::account_secrets;
pub use settings::{ConnectionSettings, TABLE_OWNER};
pub use supervisor::ChannelSupervisor;

use enco_core::*;
use enco_kernel::{
    Accepted, ChannelAction as Action, ChannelAdapter as Adapter, ChannelCallError,
    ChannelFault as Fault, ChannelIdentity as Identity, Clock, Kernel, KernelError,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

/// Why a connection stopped or could not start.
#[derive(Debug, thiserror::Error)]
pub enum ChannelError {
    /// The kernel failed to accept input or report Session facts.
    #[error(transparent)]
    Kernel(#[from] KernelError),
    /// The registry failed while reporting a mapper call's result.
    #[error(transparent)]
    Registry(#[from] enco_kernel::RegistryError),
    /// The stored connection state cannot be read.
    #[error("invalid connection state: {0}")]
    State(#[from] serde_json::Error),
    /// The protocol failed in a way that stops the connection.
    #[error(transparent)]
    Protocol(#[from] ChannelCallError),
    /// A task of the connection stopped unexpectedly.
    #[error("channel task: {0}")]
    Task(String),
    /// The owner did not complete cleanup, so its helpers may still be running.
    #[error("channel owner did not finish shutdown: {0}")]
    Unjoined(tokio::task::JoinError),
    /// The channel's configuration is invalid, such as a malformed bot token.
    #[error("channel configuration: {0}")]
    Config(String),
}

impl ChannelError {
    fn origin(&self) -> Option<MappingOrigin> {
        match self {
            Self::Protocol(ChannelCallError::Protocol(error)) => error.origin,
            _ => None,
        }
    }
}

/// A connection's committed state, which the host alone reads and writes.
#[derive(Clone, Serialize, Deserialize)]
struct State {
    protocol: Option<Value>,
    chats: BTreeMap<String, SessionId>,
    context: BTreeMap<String, Vec<EarlierMessage>>,
    everyone: std::collections::BTreeSet<String>,
    outbound: BTreeMap<SessionId, Cursor>,
    sending: Option<Delivery>,
    children: BTreeMap<SessionId, Appearance>,
    activity: BTreeMap<RunId, connection::activity::Card>,
}

/// Where a conversation's route leads; a route to an archived Session, or to one that is no more,
/// counts as no route.
enum Route {
    /// The conversation has no route.
    Unrouted,
    /// It goes to this unarchived Session.
    Live(SessionId),
    /// It led to this archived Session, so it has no route.
    Archived(SessionName),
}

impl Route {
    /// The route `conversation` has in `chats`.
    async fn of(
        kernel: &Kernel,
        chats: &BTreeMap<String, SessionId>,
        conversation: &str,
    ) -> Result<Self, ChannelError> {
        let Some(id) = chats.get(conversation) else {
            return Ok(Self::Unrouted);
        };
        let Some(session) = unless_gone(kernel.session(*id).await)? else {
            return Ok(Self::Unrouted);
        };
        Ok(match session.archived_at {
            Some(_) => Self::Archived(session.name),
            None => Self::Live(*id),
        })
    }
}

/// What was `read` of a Session; none when it is no more, for a takeover left out its creation.
fn unless_gone<T>(read: Result<T, KernelError>) -> Result<Option<T>, KernelError> {
    match read {
        Err(KernelError::UnknownSession(_)) => Ok(None),
        read => read.map(Some),
    }
}

/// How a Run's card or a child's conversation appears on the connection: what came of creating
/// it, which happens once.
#[derive(Clone, Serialize, Deserialize)]
enum Appearance {
    /// The protocol's ID for what was created: the card's message, or the conversation.
    Shown(String),
    /// The connection goes without it here: nothing is shown and nothing will be created.
    ///
    /// Creating it failed or its result is unknown, the protocol has no way to show it here, or
    /// something else shows it, such as a draft.
    Forgone,
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct Cursor {
    processed: Option<LogPos>,
    /// Where replies were going at `processed`, which is all a projection resumes from.
    destination: Option<ReplyDestination>,
}

impl Cursor {
    /// What the Log of `session` got after this cursor; none when the Session is no more.
    ///
    /// When it was taken over in there, where replies were going is read anew first: the input that
    /// chose it may be among what the takeover left out.
    async fn read_on(
        &mut self,
        kernel: &Kernel,
        session: SessionId,
    ) -> Result<Option<Vec<Entry>>, KernelError> {
        let Some(entries) = unless_gone(kernel.log(session, self.processed).await)? else {
            return Ok(None);
        };
        let taken_over = |entry: &Entry| entry.body.taken_over_at().is_some();
        if let Some(processed) = self.processed
            && entries.iter().any(taken_over)
        {
            self.destination = kernel.reply_destination(session, processed).await?;
        }
        Ok(Some(entries))
    }
}

/// A connection's state, and the deliveries that failed for good.
#[derive(Serialize)]
pub struct ChannelStatus {
    /// The connection's name in the `channel` table.
    pub name: String,
    /// The account's state key, `<protocol>:<account>`, once the mapper identified it.
    pub key: Option<String>,
    /// Where the connection is in its life.
    pub state: ChannelState,
    /// Why publishing the protocol command menu failed; the connection continues running.
    pub menu_failure: Option<String>,
    /// The latest deliveries that failed for good.
    pub recent_failures: Vec<enco_kernel::DeliveryStatus>,
}

/// Where a configured connection is in its life.
#[derive(Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ChannelState {
    /// Identifying the account; while it retries, the latest retryable failure.
    Opening {
        /// The failure the next attempt follows, absent before any failed.
        retrying: Option<ChannelFailure>,
    },
    /// Receiving and delivering.
    Running,
    /// Stopped by shutdown or a change, or on a failure that needs the owner.
    Stopped {
        /// Why it stopped, when it stopped on a failure.
        failure: Option<ChannelFailure>,
    },
    /// Not started, because another connection already owns the account.
    Duplicate {
        /// The connection that owns the account.
        owner: String,
    },
    /// Not started, because a secret the account reads is not open on this node; it opens once
    /// the owner sets it.
    AwaitingSecret {
        /// The first such secret, by name.
        secret: SecretName,
    },
}

/// Why a connection failed, and the recorded mapper call responsible, when one exists.
#[derive(Clone, Serialize)]
pub struct ChannelFailure {
    /// The failure as the owner reads it.
    pub reason: String,
    /// The recorded mapper call responsible, when one exists.
    pub origin: Option<MappingOrigin>,
}

impl From<&ChannelError> for ChannelFailure {
    fn from(error: &ChannelError) -> Self {
        Self {
            reason: error.to_string(),
            origin: error.origin(),
        }
    }
}

/// A running connection.
///
/// Shutdown signals the connection actor and all its helpers, then waits for them.
pub struct Channel {
    name: String,
    key: String,
    kernel: Arc<Kernel>,
    stop: CancellationToken,
    state: Arc<Mutex<ChannelState>>,
    menu_failure: Arc<Mutex<Option<String>>>,
    task: Mutex<Option<JoinHandle<Result<(), ChannelError>>>>,
}

pub(crate) fn lock<T>(value: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    value
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Channel {
    /// Start the connection; it carries addressed messages to Sessions and their replies back
    /// until shutdown.
    pub fn start(
        kernel: Arc<Kernel>,
        adapter: Arc<dyn Adapter>,
        settings: ConnectionSettings,
        code: CodeRef,
        clock: Arc<dyn Clock>,
        node_overview: crate::status::NodeOverview,
    ) -> Self {
        let name = settings.name.clone();
        let key = adapter.identity().key();
        let stop = CancellationToken::new();
        let state = Arc::new(Mutex::new(ChannelState::Running));
        let menu_failure = Arc::new(Mutex::new(None));
        let task = tokio::spawn({
            let kernel = kernel.clone();
            let stop = stop.clone();
            let state = state.clone();
            let key = key.clone();
            let menu_failure = menu_failure.clone();
            async move {
                let exit = connection::run(connection::Start {
                    kernel,
                    adapter,
                    settings,
                    code,
                    clock,
                    stop,
                    menu_failure,
                    node_overview,
                })
                .await;
                let failure = exit
                    .stopped
                    .as_ref()
                    .or(exit.shutdown.as_ref().err())
                    .map(ChannelFailure::from);
                if let Some(failure) = &failure {
                    tracing::error!(%key, error = %failure.reason, "channel stopped");
                }
                *lock(&state) = ChannelState::Stopped { failure };
                exit.shutdown
            }
        });
        Self {
            name,
            key,
            kernel,
            stop,
            state,
            menu_failure,
            task: Mutex::new(Some(task)),
        }
    }

    /// The connection's state and its latest failed deliveries.
    pub async fn status(&self) -> Result<ChannelStatus, KernelError> {
        let state = lock(&self.state).clone();
        let menu_failure = lock(&self.menu_failure).clone();
        Ok(ChannelStatus {
            name: self.name.clone(),
            key: Some(self.key.clone()),
            state,
            menu_failure,
            recent_failures: self.kernel.delivery_failures(&self.key).await?,
        })
    }

    /// Stop the connection and wait until it and its helpers have stopped.
    pub async fn shutdown(&self) -> Result<(), ChannelError> {
        self.stop.cancel();
        let task = lock(&self.task).take();
        if let Some(task) = task {
            task.await.map_err(ChannelError::Unjoined)??;
        }
        Ok(())
    }
}

impl Drop for Channel {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}
