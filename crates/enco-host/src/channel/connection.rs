//! The connection's actor, the only writer of its state: it accepts the owner's input, sends
//! replies and settles deliveries, one at a time.
pub(super) mod activity;
mod backtrack;
mod conversation;
mod delivery;
mod input;
mod lifecycle;
mod observation;
mod receipts;
mod status;
mod view_results;

use super::{projection, transport, *};
use crate::markdown::code;
use enco_kernel::{
    ConnectionWrite, Elsewhere, Halted, Handled, Place, SessionChange, SessionStatus, StoreError,
};
use input::Asked;
use std::collections::BTreeSet;
use tokio::{
    sync::mpsc,
    task::{JoinHandle, JoinSet},
};

struct Connection {
    kernel: Arc<Kernel>,
    store: Arc<FullNodeStore>,
    adapter: Arc<dyn Adapter>,
    pacing: Arc<transport::PacingGate>,
    identity: Identity,
    account: ChannelAccount,
    /// The hold of the account in which this node has the connection.
    held: Epoch,
    settings: ConnectionSettings,
    code: CodeRef,
    state: State,
    menu_failure: Arc<Mutex<Option<String>>>,
    clock: Arc<dyn Clock>,
    node_overview: crate::status::NodeOverview,
    stop: CancellationToken,
    /// Cancelled once the connection is to stop after the delivery it is sending.
    finish: CancellationToken,
    /// The tasks that receive from the protocol and prepare what arrives.
    receivers: JoinSet<Result<(), ChannelError>>,
    /// The Sessions whose Log may hold something to deliver.
    dirty: BTreeSet<SessionId>,
    // Receipts of the reading being accepted, sent once its acknowledgments are done; they are
    // interface responses, not Log-derived deliveries.
    receipts: Vec<Receipt>,
    in_flight: Option<InFlight>,
    /// The tasks that answer what was read: with receipts, and by letting the service let go of it.
    responses: JoinSet<Result<(), ChannelError>>,
    observations: BTreeMap<SessionId, observation::Observation>,
    activities: JoinSet<activity::Completed>,
    views: activity::Views,
}

/// What the connection says back about an accepted message.
enum Receipt {
    /// Answer the message holding this handle, with text or only to settle it.
    Answer {
        handle: String,
        text: Option<String>,
    },
    /// Say this in the conversation.
    Say { target: String, text: String },
}

struct InFlight {
    delivery: Delivery,
    task: JoinHandle<Result<Option<transport::Sent>, ChannelError>>,
}

/// Operational failure is observable state; only cleanup failures are returned by shutdown.
pub(super) struct Exit {
    pub stopped: Option<ChannelError>,
    pub shutdown: Result<(), ChannelError>,
}

/// Inputs fixed for the lifetime of this connection's actor.
pub(super) struct Start {
    pub deps: ChannelDeps,
    pub identified: Arc<dyn IdentifiedChannel>,
    pub held: HeldAccount,
    pub settings: ConnectionSettings,
    pub code: CodeRef,
    pub stop: CancellationToken,
    pub finish: CancellationToken,
    pub menu_failure: Arc<Mutex<Option<String>>>,
}

pub(super) async fn run(start: Start) -> Exit {
    let Start {
        deps:
            ChannelDeps {
                kernel,
                store,
                clock,
                node_overview,
            },
        identified,
        held,
        settings,
        code,
        stop,
        finish,
        menu_failure,
    } = start;
    let identity = identified.identity();
    let (account, epoch) = (held.account().clone(), held.epoch());
    let mut state = match State::of(&store, &account).await {
        Ok(state) => state,
        Err(error) => {
            return Exit {
                stopped: Some(error),
                shutdown: Ok(()),
            };
        }
    };
    for messages in state.context.values_mut() {
        let excess = messages.len().saturating_sub(settings.context);
        messages.drain(..excess);
    }
    state.context.retain(|_, messages| !messages.is_empty());
    let adapter = identified.connect(held.for_connection(stop.clone()));
    let mut connection = Connection {
        identity,
        account,
        held: epoch,
        pacing: Arc::new(transport::PacingGate::new(adapter.pacing())),
        kernel,
        store,
        adapter,
        settings,
        code,
        menu_failure,
        state,
        clock,
        node_overview,
        stop,
        finish,
        receivers: JoinSet::new(),
        dirty: BTreeSet::new(),
        receipts: Vec::new(),
        in_flight: None,
        responses: JoinSet::new(),
        observations: BTreeMap::new(),
        activities: JoinSet::new(),
        views: activity::Views::default(),
    };
    // Run cleanup even if recovery or acceptance fails.
    let result = connection.serve().await;
    connection.quiesce(result).await
}

impl Connection {
    /// Run the connection until it is to stop, or to finish, handling input, sends and what
    /// Sessions commit in order.
    ///
    /// First settle a delivery that the hold before this one left in flight, and read the Logs of
    /// the Sessions this connection delivers for.
    async fn serve(&mut self) -> Result<(), ChannelError> {
        self.recover_delivery().await?;
        self.register_commands().await;
        // Listened to before the Logs are read, so nothing committed after that goes unheard.
        let mut changes = self.kernel.log_changes();
        self.logs_changed(SessionChange::Any).await?;
        let mut incoming = self.start_receiving();
        let mut ticks = tokio::time::interval(crate::limits::CHANNEL_ACTIVITY_INTERVAL);
        ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            if self.stop.is_cancelled() {
                return Ok(());
            }
            if !self.finish.is_cancelled() {
                self.next_delivery().await?;
            }
            self.retire().await?;
            self.refresh_activity(false).await?;
            tokio::select! {
                biased;
                _ = self.stop.cancelled() => return Ok(()),
                result = async {
                    match &mut self.in_flight {
                        Some(flight) => (&mut flight.task).await,
                        None => std::future::pending().await,
                    }
                } => {
                    let flight = self.in_flight.take().ok_or_else(|| ChannelError::Task("send completed without an in-flight operation".into()))?;
                    if let Some(error) = self.sent(flight, result).await? { return Err(ChannelCallError::from(error).into()); }
                },
                () = self.finish.cancelled(), if self.in_flight.is_none() => return Ok(()),
                Some(result) = self.receivers.join_next() => {
                    result.map_err(|error| ChannelError::Task(error.to_string()))??;
                    return Err(ChannelError::Task("channel receiver stopped unexpectedly".into()));
                }
                Some(batch) = incoming.recv() => {
                    match batch.change {
                        transport::Change::Message(update) => self.accept(*update).await?,
                        transport::Change::Checkpoint { protocol, accepted, acknowledged } => {
                            if let Some(protocol) = protocol {
                                let mut state = self.state.clone();
                                state.protocol = Some(protocol);
                                self.commit(state, None).await?;
                            }
                            if let Some(accepted) = accepted { self.confirm_once_kept(accepted); }
                            self.answer(acknowledged);
                        }
                        transport::Change::Reset(failure) => {
                            tracing::warn!(account = %self.account, code = %failure.code, reason = %failure.message, "channel protocol state reset; reading from initial state");
                            let mut state = self.state.clone();
                            state.protocol = None;
                            self.commit(state, None).await?;
                        }
                    }
                    let _ = batch.committed.send(transport::Policy::from(&self.state));
                }
                Some(result) = self.activities.join_next() => {
                    let completed = result.map_err(|error| ChannelError::Task(error.to_string()))?;
                    self.activity_completed(completed).await?;
                }
                _ = ticks.tick() => self.refresh_activity(true).await?,
                _ = async {
                    match self.views.retry_at {
                        Some(at) => tokio::time::sleep_until(at).await,
                        None => std::future::pending().await,
                    }
                } => self.views.retry_at = None,
                Some(result) = self.responses.join_next() => {
                    result.map_err(|error| ChannelError::Task(error.to_string()))??;
                }
                change = changes.next() => self.logs_changed(change).await?,
            }
        }
    }

    /// Let the reader go on, on which the service lets go of what was read before, once another
    /// node has that as well or this one is sure to be in contact.
    fn confirm_once_kept(&mut self, accepted: tokio::sync::oneshot::Sender<()>) {
        let (store, account) = (self.store.clone(), self.account.clone());
        let stop = self.stop.clone();
        self.responses.spawn(async move {
            let kept = store.until_kept(&account);
            if let Some(kept) = stop.run_until_cancelled(kept).await {
                kept?;
                let _ = accepted.send(());
            }
            Ok(())
        });
    }

    fn start_receiving(&mut self) -> mpsc::Receiver<transport::Batch> {
        let (batches, incoming) = mpsc::channel(1);
        let (readings, received) = mpsc::unbounded_channel();
        let adapter = self.adapter.clone();
        let protocol = self.state.protocol.clone();
        let stop = self.stop.clone();
        let kernel = self.kernel.clone();
        let code = self.code;
        self.receivers.spawn(async move {
            let pending = readings.clone();
            let result = health::call(
                &kernel,
                &code,
                adapter.receive(protocol, readings, stop.clone()),
            )
            .await;
            let unexpected = result.is_ok() && !stop.is_cancelled();
            stop.cancel();
            drop(pending);
            if unexpected {
                return Err(ChannelError::Task(
                    "channel receiver stopped unexpectedly".into(),
                ));
            }
            result
        });
        let preparation = transport::Reader {
            adapter: self.adapter.clone(),
            identity: self.identity.clone(),
            kernel: self.kernel.clone(),
            store: self.store.clone(),
            settings: self.settings.clone(),
            code: self.code,
            clock: self.clock.clone(),
        }
        .prepare(
            transport::Policy::from(&self.state),
            received,
            batches,
            self.stop.clone(),
        );
        self.receivers.spawn(preparation);
        incoming
    }

    /// Signal stop, then wait for the send in flight and every task to finish.
    async fn quiesce(mut self, result: Result<(), ChannelError>) -> Exit {
        self.stop.cancel();
        let mut exit = Exit {
            stopped: result.err(),
            shutdown: Ok(()),
        };
        if let Some(mut flight) = self.in_flight.take() {
            let result = (&mut flight.task).await;
            match self.sent(flight, result).await {
                Ok(Some(error)) => {
                    exit.stopped
                        .get_or_insert(ChannelCallError::from(error).into());
                }
                Ok(None) => {}
                Err(error) => exit.shutdown = Err(error),
            }
        }
        for tasks in [&mut self.receivers, &mut self.responses] {
            while let Some(result) = tasks.join_next().await {
                match result {
                    Ok(Ok(())) => {}
                    Ok(Err(error)) => {
                        exit.stopped.get_or_insert(error);
                    }
                    Err(error) => exit.shutdown = Err(ChannelError::Task(error.to_string())),
                }
            }
        }
        while let Some(result) = self.activities.join_next().await {
            match result {
                Ok(completed) => {
                    if let Err(error) = self.activity_completed(completed).await {
                        exit.shutdown = Err(error);
                    }
                }
                Err(error) => exit.shutdown = Err(ChannelError::Task(error.to_string())),
            }
        }
        exit
    }

    /// Go on with `state`, done with what was `handled`, if anything was.
    async fn commit(&mut self, state: State, handled: Option<Handled>) -> Result<(), ChannelError> {
        self.write(state, handled, None).await.map(drop)
    }

    /// Accept one protocol update that gives no Session anything now, with the state it leads to.
    async fn commit_update(&mut self, state: State, update: String) -> Result<(), ChannelError> {
        self.commit(state, Some(Handled::Update(update))).await
    }

    async fn write(
        &mut self,
        state: State,
        handled: Option<Handled>,
        event: Option<Event>,
    ) -> Result<Vec<Accepted>, ChannelError> {
        let accepted = self
            .kernel
            .accept(
                event.as_slice(),
                Some(&ConnectionWrite {
                    account: self.account.clone(),
                    held: self.held,
                    state: serde_json::to_value(&state)?,
                    handled,
                }),
            )
            .await?;
        self.state = state;
        Ok(accepted)
    }

    /// The unarchived Sessions, marking the one this conversation goes to and naming the node each
    /// is on that is not on this one.
    async fn sessions(&self, state: &State, asked: &Asked) -> Result<String, ChannelError> {
        let routed = self.destination(state, asked).await?;
        let current = routed.ok().and_then(|routed| routed.destination.session());
        let sessions = self.kernel.sessions().await?;
        let listed: Vec<_> = sessions
            .iter()
            .filter(|status| status.session.archived_at.is_none())
            .map(|status| {
                let SessionStatus {
                    session,
                    place,
                    holder_absence,
                } = status;
                let name = code(&session.name);
                let mut line = if Some(session.id) == current {
                    format!("- **{name}** (current)")
                } else {
                    format!("- {name}")
                };
                if let Place::Elsewhere(elsewhere) = place {
                    let node = &self.node_overview;
                    let whereabouts = node.whereabouts(session, elsewhere, holder_absence.as_ref());
                    line.push_str(&format!(" · {whereabouts}"));
                }
                line
            })
            .collect();
        Ok(if listed.is_empty() {
            "No Sessions yet. Send a message to open `main`.".into()
        } else {
            listed.join("\n")
        })
    }
}
