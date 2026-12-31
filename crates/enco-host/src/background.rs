//! The commands that go on in the background on this node.
//!
//! A process, its output and the means to stop it are on the machine that started it, so one owner
//! there has them all. It has a command from before the call that started it returns until the end
//! of the command is in the Inbox of its Session, whichever node holds that Session by then.
//! Whether the Session still waits for the command, or was halted since, is not kept here: the store
//! says so. The files that the output goes to are the owner's as well, and it removes those that are
//! old.
mod output_file;
mod owner;

use crate::{
    command_process::CommandProcess,
    following::Following,
    output::BothEnds,
    store::{FullNodeStore, OngoingBackgroundCommand},
};
use enco_core::*;
use enco_kernel::{Clock, KernelError};
use owner::{Owner, Request};
use std::{io, sync::Arc};
use tokio::{
    sync::{mpsc, oneshot},
    task::JoinError,
};

/// This node's commands in the background.
///
/// It keeps the commands running that calls wait for no longer, tells their Sessions how they
/// ended, and stops them. It also says which have not ended yet, here and on the other nodes.
pub struct BackgroundCommands {
    clock: Arc<dyn Clock>,
    requests: mpsc::UnboundedSender<Request>,
    owner: Following,
}

/// A command that a call left running: it had not ended when the call stopped waiting for it.
pub(crate) struct LeftRunning {
    pub session: SessionRef,
    pub call: CallId,
    /// The whole command line.
    pub line: String,
    pub started_at: DateTime<Utc>,
    pub process: Box<CommandProcess>,
    /// What it has written so far.
    pub written: BothEnds,
}

/// Why a command was not stopped.
#[derive(Debug, thiserror::Error)]
pub(crate) enum NotStopped {
    /// The Session has no command with this ID running here; it has these.
    #[error("no such command is running")]
    NotRunning(Vec<OngoingBackgroundCommand>),
    /// The command goes on.
    #[error("it could not be stopped and runs on: {0}")]
    Failed(io::Error),
    /// Every command here ends now.
    #[error("Enco is shutting down, and stops it")]
    ShuttingDown,
}

impl BackgroundCommands {
    /// Start the owner of the commands of `store`'s node, whose home is `home`.
    ///
    /// It first tells the Sessions of those that ran here when Enco stopped.
    pub fn start(store: Arc<FullNodeStore>, home: Home, clock: Arc<dyn Clock>) -> Arc<Self> {
        let (requests, asked) = mpsc::unbounded_channel();
        let owner = Owner::new(store, home, clock.clone());
        Arc::new(Self {
            clock,
            requests,
            owner: Following::start(|stop| owner.run(asked, stop)),
        })
    }

    /// The time now, by the clock that times the commands here.
    pub(crate) fn now(&self) -> DateTime<Utc> {
        self.clock.now()
    }

    /// Keep a command running. Returns what its call settles with, and the last part of what it has
    /// written so far.
    ///
    /// From then on its output goes to a file, and its end is told. When this fails, the command was
    /// killed.
    pub(crate) async fn keep_running(
        &self,
        left: LeftRunning,
    ) -> io::Result<(BackgroundCommand, String)> {
        let left = Box::new(left);
        let kept = self.ask(|answer| Request::Keep { left, answer }).await;
        kept.unwrap_or_else(|| Err(io::Error::other("Enco is shutting down")))
    }

    /// Stop the command that `call` of `session` left running here, with every program it started.
    ///
    /// Once this returns, the command has ended and its Session was told, as of any other end.
    pub(crate) async fn stop(&self, session: SessionId, call: CallId) -> Result<(), NotStopped> {
        let stopped = self.ask(|answer| Request::Stop {
            session,
            call,
            answer,
        });
        stopped.await.unwrap_or(Err(NotStopped::ShuttingDown))
    }

    /// The commands of `session`, or of every Session, that have not ended yet, in the order they
    /// were started.
    ///
    /// Those on this node are the ones that run here now. One on another node counts until this
    /// node hears that it has ended.
    pub(crate) async fn ongoing(
        &self,
        session: Option<SessionId>,
    ) -> Result<Vec<OngoingBackgroundCommand>, KernelError> {
        let ongoing = self.ask(|answer| Request::List { session, answer }).await;
        Ok(ongoing.ok_or(KernelError::ShuttingDown)??)
    }

    /// Ask the owner, and wait for its answer; none when it is shutting down.
    async fn ask<T>(&self, request: impl FnOnce(oneshot::Sender<T>) -> Request) -> Option<T> {
        let (answer, answered) = oneshot::channel();
        // A request that the owner takes no more is dropped, and `answer` with it.
        let _ = self.requests.send(request(answer));
        answered.await.ok()
    }

    /// Stop every command that still runs here, and wait until each has ended.
    ///
    /// Their Sessions are told once Enco has started again. No call may leave a command running
    /// here any more.
    pub async fn shutdown(&self) -> Result<(), JoinError> {
        self.owner.shutdown().await
    }
}
