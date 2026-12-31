//! Connections between a messaging protocol and Sessions.
//!
//! A connection owns its routing state; adapters own only protocol interpretation. An account has a
//! connection on the node that holds it, and the nodes the owner lists for it take turns at that.
mod account;
mod connection;
mod health;
mod projection;
mod settings;
mod state;
mod supervisor;
mod transport;
pub(crate) use settings::account_secrets;
pub use settings::{ConnectionSettings, TABLE_OWNER};
use state::{Appearance, Cursor, Route, State};
pub use supervisor::ChannelSupervisor;

use crate::store::FullNodeStore;
pub use crate::store::HeldAccount;
use enco_core::*;
use enco_kernel::{
    Accepted, ChannelAction as Action, ChannelAdapter as Adapter, ChannelCallError,
    ChannelFault as Fault, ChannelIdentity as Identity, Clock, IdentifiedChannel, Kernel,
    KernelError, StoreError,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};
use tokio::{sync::watch, task::JoinHandle};
use tokio_util::sync::CancellationToken;

/// Why a connection stopped or could not start.
#[derive(Debug, thiserror::Error)]
pub enum ChannelError {
    /// The kernel failed to accept input or report Session facts.
    #[error(transparent)]
    Kernel(#[from] KernelError),
    /// What the store has of the account could not be read or written.
    #[error(transparent)]
    Store(#[from] StoreError),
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
    /// The connection's task did not complete its cleanup, so its helpers may still be running.
    #[error("a channel connection did not finish its shutdown: {0}")]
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

    /// Whether this says only that the node does not hold the account any more.
    fn is_not_held(&self) -> bool {
        matches!(
            self,
            Self::Kernel(KernelError::Store(StoreError::AccountNotHeld { .. }))
                | Self::Protocol(ChannelCallError::NotSent(_))
        )
    }

    /// The protocol's failure, when the same may go well once this node tries again after a while.
    fn retryable_fault(&self) -> Option<&Fault> {
        match self {
            Self::Protocol(ChannelCallError::Protocol(fault))
                if !fault.fatal && fault.failure.retryable =>
            {
                Some(fault)
            }
            _ => None,
        }
    }
}

/// What every connection of this node works with.
#[derive(Clone)]
pub struct ChannelDeps {
    /// Takes the input, and gives what the Sessions say.
    pub kernel: Arc<Kernel>,
    /// Holds the accounts, and keeps what their connections commit.
    pub store: Arc<FullNodeStore>,
    /// Gives an input the time it arrived.
    pub clock: Arc<dyn Clock>,
    /// Says what `/status` and the receipts show of this node beside a Session.
    pub node_overview: crate::status::NodeOverview,
}

impl ChannelDeps {
    /// The latest deliveries through `account` that failed for good.
    ///
    /// Those of a Session this node has no more are left out: nothing can be done about them.
    async fn recent_failures(
        &self,
        account: &ChannelAccount,
    ) -> Result<Vec<DeliveryFailure>, KernelError> {
        let mut failures = Vec::new();
        for settlement in self.store.delivery_failures(account).await? {
            let session = self.kernel.session(settlement.delivery.session).await;
            if let Some(session) = unless_gone(session)? {
                let session = session.reference();
                failures.push(DeliveryFailure {
                    settlement,
                    session,
                });
            }
        }
        Ok(failures)
    }
}

/// What was `read` of a Session; none when it is no more, for a takeover left out its creation.
fn unless_gone<T>(read: Result<T, KernelError>) -> Result<Option<T>, KernelError> {
    match read {
        Err(KernelError::UnknownSession(_)) => Ok(None),
        read => read.map(Some),
    }
}

/// A delivery that failed for good, and whose reply it was.
#[derive(Serialize)]
pub struct DeliveryFailure {
    /// What was delivered, and what came of it.
    #[serde(flatten)]
    pub settlement: DeliverySettlement,
    /// The Session that said it.
    pub session: SessionRef,
}

/// A connection's state, and the deliveries that failed for good.
#[derive(Serialize)]
pub struct ChannelStatus {
    /// The connection's name in the `channel` table.
    pub name: String,
    /// The account, once the service said which it is.
    pub account: Option<ChannelAccount>,
    /// Where the connection is in its life.
    pub state: ChannelState,
    /// Why publishing the protocol command menu failed; the connection continues running.
    pub menu_failure: Option<String>,
    /// The latest deliveries that failed for good.
    pub recent_failures: Vec<DeliveryFailure>,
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
    /// This node can serve the account, and takes it when its turn comes.
    Standby {
        /// The node that holds the account now; absent while none does.
        holder: Option<NodeName>,
        /// Why this node lets the others listed go first for now, wherever the owner lists it: what
        /// the service failed with when this node last served the account.
        others_first: Option<ChannelFailure>,
        /// Why the copy this node keeps of the connection takes nothing more, if so: once it took
        /// the account it would go on from there.
        copy_stopped: Option<String>,
    },
    /// Receiving and delivering, or waiting to while this node is out of contact.
    Running,
    /// Stopped by shutdown or a change, or on a failure that needs the owner.
    Stopped {
        /// Why it stopped, when it stopped on a failure.
        failure: Option<ChannelFailure>,
    },
    /// Not started, because another connection of this node serves the account, or is to.
    Duplicate {
        /// The name of that connection.
        served_by: String,
    },
    /// Not started, because a secret the account reads is not open on this node; it opens once
    /// the owner sets it.
    AwaitingSecret {
        /// The first such secret, by name.
        secret: SecretName,
    },
    /// Not for this node: the owner lists others for the account.
    ///
    /// Which account it is takes the account's secrets to find out, so this node does not know
    /// which of them serves it.
    Elsewhere {
        /// The nodes listed.
        nodes: Nodes,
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

/// The connection of an account that this node holds.
///
/// Shutdown signals the connection actor and all its helpers, then waits for them.
pub struct Channel {
    name: String,
    account: ChannelAccount,
    deps: ChannelDeps,
    stop: CancellationToken,
    finish: CancellationToken,
    state: Arc<Mutex<ChannelState>>,
    menu_failure: Arc<Mutex<Option<String>>>,
    ended: watch::Receiver<Option<Ended>>,
    task: Mutex<Option<JoinHandle<Result<(), ChannelError>>>>,
}

/// Why a connection ended.
#[derive(Clone)]
enum Ended {
    /// It was told to stop, or to finish.
    Finished,
    /// This node does not hold the account any more.
    NotHeld,
    /// It read nothing for so long that another node may fare better, and this is what the service
    /// failed with last.
    Unanswered(ChannelFailure),
    /// It failed in a way that needs the owner, as its state says.
    Failed,
}

pub(crate) fn lock<T>(value: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    value
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Channel {
    /// Start the connection of the `identified` account in the hold `held`.
    ///
    /// It carries addressed messages to Sessions and their replies back until shutdown, until
    /// `stop` is cancelled, or until the hold ends.
    pub fn start(
        deps: ChannelDeps,
        identified: Arc<dyn IdentifiedChannel>,
        held: HeldAccount,
        settings: ConnectionSettings,
        code: CodeRef,
        stop: &CancellationToken,
    ) -> Self {
        let name = settings.name.clone();
        let account = held.account().clone();
        let (stop, finish) = (stop.child_token(), CancellationToken::new());
        let state = Arc::new(Mutex::new(ChannelState::Running));
        let menu_failure = Arc::new(Mutex::new(None));
        let (ending, ended) = watch::channel(None);
        let start = connection::Start {
            deps: deps.clone(),
            identified,
            held,
            settings,
            code,
            stop: stop.clone(),
            finish: finish.clone(),
            menu_failure: menu_failure.clone(),
        };
        let task = tokio::spawn({
            let (state, account) = (state.clone(), account.clone());
            async move {
                let exit = connection::run(start).await;
                let failed = exit.stopped.as_ref().or(exit.shutdown.as_ref().err());
                let (why, failure) = match failed {
                    None => (Ended::Finished, None),
                    Some(error) if error.is_not_held() => (Ended::NotHeld, None),
                    Some(error) => {
                        tracing::error!(%account, %error, "channel stopped");
                        let failure = ChannelFailure::from(error);
                        let why = match error.retryable_fault() {
                            Some(_) => Ended::Unanswered(failure.clone()),
                            None => Ended::Failed,
                        };
                        (why, Some(failure))
                    }
                };
                *lock(&state) = ChannelState::Stopped { failure };
                ending.send_replace(Some(why));
                match exit.shutdown {
                    Err(error) if error.is_not_held() => Ok(()),
                    shutdown => shutdown,
                }
            }
        });
        Self {
            name,
            account,
            deps,
            stop,
            finish,
            state,
            menu_failure,
            ended,
            task: Mutex::new(Some(task)),
        }
    }

    /// The connection's state and its latest failed deliveries.
    pub async fn status(&self) -> Result<ChannelStatus, KernelError> {
        let state = lock(&self.state).clone();
        let menu_failure = lock(&self.menu_failure).clone();
        Ok(ChannelStatus {
            name: self.name.clone(),
            account: Some(self.account.clone()),
            state,
            menu_failure,
            recent_failures: self.deps.recent_failures(&self.account).await?,
        })
    }

    /// Have the connection stop once it has sent the reply it is sending, so that another node goes
    /// on after it; why it ended, once it has.
    async fn finish(&self) -> Ended {
        self.finish.cancel();
        self.ended().await
    }

    /// Why the connection ended, once it and its helpers have.
    async fn ended(&self) -> Ended {
        let mut ended = self.ended.clone();
        let ended = ended.wait_for(Option::is_some).await.ok();
        // A task that stopped without saying why did not finish its shutdown, which fails then.
        ended
            .and_then(|ended| ended.clone())
            .unwrap_or(Ended::Failed)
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
