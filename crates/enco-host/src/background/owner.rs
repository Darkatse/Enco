//! The loop that owns the commands in the background.
//!
//! A task follows each command to its end. The loop starts these tasks, tells the Sessions what came
//! of the commands, and stops those that are to stop.
use super::{
    LeftRunning, NotStopped,
    output_file::{OutputFile, last_part_in, remove_old_files},
};
use crate::{
    clock::wait_until,
    command_process::{CommandProcess, Ended, Progress},
    limits::{COMMAND_LINE_CHARS, COMMAND_RETRY_PAUSE},
    store::{FullNodeStore, OngoingBackgroundCommand},
};
use enco_core::*;
use enco_kernel::{Clock, SessionChange, Store, StoreError, one_line};
use std::{collections::BTreeMap, io, slice, sync::Arc};
use tokio::{
    sync::{mpsc, oneshot},
    task::{JoinError, JoinSet},
    time::Instant,
};
use tokio_util::sync::CancellationToken;

/// What is asked of the owner.
pub(super) enum Request {
    /// Keep this command running. The answer is what its call settles with, and the last part of what
    /// it has written so far.
    Keep {
        left: Box<LeftRunning>,
        answer: oneshot::Sender<io::Result<(BackgroundCommand, String)>>,
    },
    /// Stop this command of the Session. The answer comes once it has ended.
    Stop {
        session: SessionId,
        call: CallId,
        answer: StopAnswer,
    },
    /// List the commands of `session`, or of every Session, that have not ended yet.
    List {
        session: Option<SessionId>,
        answer: oneshot::Sender<Result<Vec<OngoingBackgroundCommand>, StoreError>>,
    },
}

type StopAnswer = oneshot::Sender<Result<(), NotStopped>>;

/// A command that runs here. The task that follows it has its process.
struct Running {
    ongoing: OngoingBackgroundCommand,
    /// Has the task stop it.
    stop: CancellationToken,
    /// Who waits for it to be stopped.
    waiting: Vec<StopAnswer>,
}

/// Why a task no longer follows a command.
enum Followed {
    /// It has ended.
    Ended {
        end: BackgroundCommandEnd,
        /// The last part of its output.
        output: String,
    },
    /// It was to be stopped and could not be, so it goes on.
    NotStopped {
        error: io::Error,
        process: Box<CommandProcess>,
        output: OutputFile,
    },
}

/// The commands of this node, each by the call that started it.
pub(super) struct Owner {
    store: Arc<FullNodeStore>,
    home: Home,
    clock: Arc<dyn Clock>,
    running: BTreeMap<CallId, Running>,
    /// Commands that have ended, each with the input that says so and that the Inbox has yet to
    /// take.
    untold: BTreeMap<CallId, Event>,
    /// One for each running command.
    tasks: JoinSet<(CallId, Followed)>,
    /// When to try again what could not be done; absent when nothing is left undone.
    retry_at: Option<Instant>,
}

impl Owner {
    pub fn new(store: Arc<FullNodeStore>, home: Home, clock: Arc<dyn Clock>) -> Self {
        Self {
            store,
            home,
            clock,
            running: BTreeMap::new(),
            untold: BTreeMap::new(),
            tasks: JoinSet::new(),
            retry_at: None,
        }
    }

    /// Own the commands until `stop`, and then stop those that still run.
    pub async fn run(
        mut self,
        mut requests: mpsc::UnboundedReceiver<Request>,
        stop: CancellationToken,
    ) {
        // Listened to before every Session is looked at, so nothing that changes after is missed.
        let mut logs = self.store.log_changes();
        let mut inboxes = self.store.inbox_changes();
        let mut applied = self.store.applied();
        self.reconcile(SessionChange::Any).await;
        loop {
            let retry_at = self.retry_at;
            tokio::select! {
                biased;
                () = stop.cancelled() => break,
                Some(request) = requests.recv() => self.answer(request).await,
                Some(joined) = self.tasks.join_next() => match returned(joined) {
                    (call, Followed::Ended { end, output }) => self.ended(call, end, output).await,
                    (call, Followed::NotStopped { error, process, output }) => {
                        self.not_stopped(call, &error, process, output);
                    }
                },
                changed = logs.next() => self.reconcile(changed).await,
                changed = inboxes.next() => self.reconcile(changed).await,
                // The control plane may have archived a root, which changes no Log or Inbox here
                // when another node holds it.
                Ok(()) = applied.changed() => self.reconcile(SessionChange::Any).await,
                () = wait_until(retry_at) => {
                    self.retry_at = None;
                    self.tell_untold().await;
                    self.reconcile(SessionChange::Any).await;
                }
            }
        }
        self.stop_all().await;
    }

    async fn answer(&mut self, request: Request) {
        match request {
            Request::Keep { left, answer } => {
                let session = left.session.id;
                // The call may have been given up meanwhile; the command goes on all the same.
                let _ = answer.send(self.keep(*left).await);
                // The Session may have been halted meanwhile as well.
                self.reconcile(SessionChange::One(session)).await;
            }
            Request::Stop {
                session,
                call,
                answer,
            } => match self.running.get_mut(&call) {
                Some(running) if running.ongoing.session.id == session => {
                    running.waiting.push(answer);
                    running.stop.cancel();
                }
                _ => {
                    let running = self.running_of(Some(session));
                    let running = running.map(|running| running.ongoing.clone()).collect();
                    let _ = answer.send(Err(NotStopped::NotRunning(running)));
                }
            },
            Request::List { session, answer } => {
                let _ = answer.send(self.ongoing(session).await);
            }
        }
    }

    /// Have the output of a command go to a file from now on, and follow the command to its end. The
    /// files that are old make room first.
    async fn keep(&mut self, left: LeftRunning) -> io::Result<(BackgroundCommand, String)> {
        let LeftRunning {
            session,
            call,
            line,
            started_at,
            process,
            written,
        } = left;
        let directory = self.home.data().join("commands");
        tokio::fs::create_dir_all(&directory).await?;
        let in_use = self.running.keys().copied().map(output_file_name).collect();
        if let Err(error) = remove_old_files(&directory, &in_use).await {
            // They are left to the next command that goes on.
            tracing::warn!(%error, "old output of commands in the background is not removed");
        }
        let path = directory.join(output_file_name(call));
        let output = OutputFile::create(&path, &written.into_text()).await?;
        let so_far = output.last_part().to_owned();
        let command = BackgroundCommand {
            node: self.store.node(),
            line: one_line([line.as_str()], COMMAND_LINE_CHARS),
            started_at,
            output_file: self.home.portable(&path),
        };
        let running = Running {
            ongoing: OngoingBackgroundCommand {
                session,
                call,
                command: command.clone(),
            },
            stop: self.start_following(call, process, output),
            waiting: Vec::new(),
        };
        self.running.insert(call, running);
        Ok((command, so_far))
    }

    /// Start the task that follows the command of `call`. The token has it stop the command.
    fn start_following(
        &mut self,
        call: CallId,
        process: Box<CommandProcess>,
        output: OutputFile,
    ) -> CancellationToken {
        let stop = CancellationToken::new();
        let following = follow(process, output, stop.clone());
        self.tasks.spawn(async move { (call, following.await) });
        stop
    }

    /// The commands of `session`, or of every Session, that have not ended yet, in the order they
    /// were started.
    ///
    /// Of its own node only this loop can tell. The Log says nothing of a command when the answer to
    /// its call was lost, and still has one that has ended while its end is untold.
    async fn ongoing(
        &self,
        session: Option<SessionId>,
    ) -> Result<Vec<OngoingBackgroundCommand>, StoreError> {
        let mut ongoing = self.store.awaited_background_commands(session).await?;
        ongoing.retain(|awaited| !self.is_on_this_node(&awaited.command));
        let running = self.running_of(session);
        ongoing.extend(running.map(|running| running.ongoing.clone()));
        ongoing.sort_by_key(|ongoing| ongoing.command.started_at);
        Ok(ongoing)
    }

    /// The commands of `session`, or of every Session, that run here.
    fn running_of(&self, session: Option<SessionId>) -> impl Iterator<Item = &Running> {
        let running = self.running.values();
        running.filter(move |running| {
            session.is_none_or(|session| session == running.ongoing.session.id)
        })
    }

    fn is_on_this_node(&self, command: &BackgroundCommand) -> bool {
        command.node.id == self.store.node().id
    }

    /// The command of `call` has ended: tell its Session, and then whoever waits for that.
    async fn ended(&mut self, call: CallId, end: BackgroundCommandEnd, output: String) {
        if let Some(running) = self.running.remove(&call) {
            let ended = BackgroundCommandEnded {
                call,
                command: running.ongoing.command,
                end,
                output,
            };
            self.tell(running.ongoing.session.id, ended).await;
            for waiting in running.waiting {
                let _ = waiting.send(Ok(()));
            }
        }
    }

    /// The command of `call` could not be stopped: say so to whoever waits for that, and follow the
    /// command further.
    fn not_stopped(
        &mut self,
        call: CallId,
        error: &io::Error,
        process: Box<CommandProcess>,
        output: OutputFile,
    ) {
        tracing::error!(%error, %call, "a command in the background could not be stopped");
        let stop = self.start_following(call, process, output);
        if let Some(running) = self.running.get_mut(&call) {
            running.stop = stop;
            for waiting in running.waiting.drain(..) {
                let error = io::Error::new(error.kind(), error.to_string());
                let _ = waiting.send(Err(NotStopped::Failed(error)));
            }
        }
    }

    /// Bring the commands here in line with what the store has of the Session that `changed`.
    ///
    /// Either side may know of a command that the other does not. The Log need not say that a command
    /// here goes on, and a command that the Log tells of may have ended with Enco.
    async fn reconcile(&mut self, changed: SessionChange) {
        let session = match changed {
            SessionChange::One(session) => Some(session),
            SessionChange::Any => None,
        };
        let reconciled = async {
            self.stop_halted(session).await?;
            self.tell_cut_off(session).await
        };
        if let Err(error) = reconciled.await {
            tracing::error!(%error, "the commands in the background are not in line with their Sessions yet");
            self.retry_soon();
        }
    }

    /// Stop the commands of `session`, or of every Session, that a halt or an archive came after.
    async fn stop_halted(&self, session: Option<SessionId>) -> Result<(), StoreError> {
        for running in self.running_of(session) {
            let OngoingBackgroundCommand { session, call, .. } = &running.ongoing;
            if self.store.halted_since(session.id, *call).await? {
                running.stop.cancel();
            }
        }
        Ok(())
    }

    /// Tell `session`, or every Session, which of the commands it waits for were cut off: those that
    /// ran on this node, and that it no longer has because Enco stopped.
    async fn tell_cut_off(&mut self, session: Option<SessionId>) -> Result<(), StoreError> {
        for awaited in self.store.awaited_background_commands(session).await? {
            let OngoingBackgroundCommand {
                session,
                call,
                command,
            } = awaited;
            let is_at_hand = self.running.contains_key(&call) || self.untold.contains_key(&call);
            if !self.is_on_this_node(&command) || is_at_hand {
                continue;
            }
            let output = last_part_in(&self.home.expand(&command.output_file)).await;
            let ended = BackgroundCommandEnded {
                call,
                command,
                end: BackgroundCommandEnd::CutOff,
                output: output.unwrap_or_default(),
            };
            self.tell(session.id, ended).await;
        }
        Ok(())
    }

    /// Tell `session` that a command of its has `ended`, at once or as soon as the Inbox takes it.
    async fn tell(&mut self, session: SessionId, ended: BackgroundCommandEnded) {
        let call = ended.call;
        let event = Event {
            id: EventId::of_background_command_end(call),
            session,
            source: EventSource::Enco,
            body: EventBody::BackgroundCommandEnded(ended),
            received_at: self.clock.now(),
        };
        if let Err(error) = self.write(call, event).await {
            tracing::warn!(%error, %call, "the end of a command in the background is not told yet");
        }
    }

    /// Write `event`, the end of the command of `call`, to the Inbox here. One that cannot be written
    /// now is tried again later.
    ///
    /// That may take a while: when the Session is on another node, this one may not have heard of it
    /// yet.
    async fn write(&mut self, call: CallId, event: Event) -> Result<(), StoreError> {
        // A refusal is an answer as well: the Session was halted or archived, and is told nothing.
        let written = self.store.accept(slice::from_ref(&event), None).await;
        if let Err(error) = written {
            self.untold.insert(call, event);
            self.retry_soon();
            return Err(error);
        }
        Ok(())
    }

    /// Try again to tell every end that could not be told.
    async fn tell_untold(&mut self) {
        for (call, event) in std::mem::take(&mut self.untold) {
            // Why it could not be told is in the host's log from the first time.
            let _ = self.write(call, event).await;
        }
    }

    fn retry_soon(&mut self) {
        self.retry_at = Some(Instant::now() + COMMAND_RETRY_PAUSE);
    }

    /// Stop every command, and wait until each has ended. Tell the ends of those that ended by
    /// themselves.
    ///
    /// Of a command that is stopped here nothing is told. The next start finds it cut off, as after
    /// a loss of power.
    async fn stop_all(&mut self) {
        for running in self.running.values() {
            running.stop.cancel();
        }
        while let Some(joined) = self.tasks.join_next().await {
            match returned(joined) {
                (call, Followed::Ended { end, output }) => {
                    if matches!(end, BackgroundCommandEnd::Exited { .. }) {
                        self.ended(call, end, output).await;
                    }
                }
                (call, Followed::NotStopped { error, .. }) => {
                    tracing::error!(%error, %call, "a command in the background could not be stopped");
                }
            }
        }
        self.tell_untold().await;
    }
}

/// The name of the file that the output of the command of `call` goes to.
fn output_file_name(call: CallId) -> String {
    format!("{call}.out")
}

/// What a task returned. The tasks here are never cancelled, so one that returned nothing panicked.
fn returned<T>(joined: Result<T, JoinError>) -> T {
    joined.unwrap_or_else(|error| std::panic::resume_unwind(error.into_panic()))
}

/// Write what the command writes to `output` until it ends, and stop it once `stop` is cancelled.
async fn follow(
    mut process: Box<CommandProcess>,
    mut output: OutputFile,
    stop: CancellationToken,
) -> Followed {
    // Set once it was to be stopped: whether that is what ended it.
    let mut stopped = None;
    loop {
        let progress = tokio::select! {
            biased;
            () = stop.cancelled(), if stopped.is_none() => match process.kill() {
                Ok(was_running) => {
                    stopped = Some(was_running);
                    continue;
                }
                Err(error) => return Followed::NotStopped { error, process, output },
            },
            progress = process.next() => progress,
        };
        let end = match progress {
            Ok(Progress::Wrote(text)) => {
                output.write(&text).await;
                continue;
            }
            Ok(Progress::Ended(_)) if stopped == Some(true) => BackgroundCommandEnd::Stopped,
            Ok(Progress::Ended(Ended { exit_code, .. })) => {
                BackgroundCommandEnd::Exited { code: exit_code }
            }
            Err(error) => {
                // Nothing more can be learned of it, and dropping the process kills it.
                tracing::error!(%error, "a command in the background is not followed any further");
                BackgroundCommandEnd::Exited { code: None }
            }
        };
        return Followed::Ended {
            end,
            output: output.last_part().to_owned(),
        };
    }
}
