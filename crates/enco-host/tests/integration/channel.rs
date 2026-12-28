#![expect(clippy::unwrap_used, reason = "test coordination fails by panicking")]
mod activity;
mod backtrack;
mod children;
mod conversation;
mod elsewhere;
mod files;
mod groups;
mod lifecycle;
mod outgoing;
mod silence;
mod status;
mod supervisor;
mod topics;
use crate::support;

use async_trait::async_trait;
use enco_core::*;
use enco_host::{
    FullNodeStore,
    channel::{Channel, ChannelState, ConnectionSettings},
};
use enco_kernel::{
    ChannelAction as Action, ChannelActivity, ChannelActivityUpdate, ChannelAdapter as Adapter,
    ChannelAttachment as Attachment, ChannelCallError, ChannelCommand,
    ChannelContent as MessageContent, ChannelFault as Fault, ChannelIdentity as Identity,
    ChannelInput as Input, ChannelMessage, ChannelQuotedMessage, ChannelReading, ChannelSent,
    ConnectionWrite, ContextError, ContextQuery, ContextSource, Fetched, Kernel, LogReader,
    OfferedMemories, Store,
};
use serde_json::{Value, json};
use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::Duration,
};
use support::*;
use tokio::sync::{Mutex, mpsc, oneshot};

struct Update {
    key: String,
    origin: MappingOrigin,
    protocol: Value,
    input: Input,
}
struct Activity {
    target: String,
    shown: Option<String>,
    replies_here: bool,
    update: ChannelActivityUpdate,
    result: oneshot::Sender<Result<Option<String>, Fault>>,
}

impl Activity {
    fn view(&self) -> Option<&ChannelActivity> {
        match &self.update {
            ChannelActivityUpdate::View(view) => Some(view),
            _ => None,
        }
    }
}
struct OpenConversation {
    beside: String,
    session: Vec<String>,
    result: oneshot::Sender<Result<Option<String>, Fault>>,
}
struct CloseConversation {
    target: String,
    result: oneshot::Sender<Result<(), Fault>>,
}

struct Send {
    target: String,
    text: String,
    file: Option<FileData>,
    /// The ID the service gives the message if the send succeeds.
    id: String,
    result: oneshot::Sender<Result<(), Fault>>,
}

struct Fetch<T> {
    locator: String,
    result: oneshot::Sender<Result<Fetched<T>, Fault>>,
}

impl<T> Fetch<T> {
    async fn ask(
        requests: &mpsc::UnboundedSender<Self>,
        locator: &str,
    ) -> Result<Fetched<T>, ChannelCallError> {
        let (result, receive) = oneshot::channel();
        requests
            .send(Fetch {
                locator: locator.into(),
                result,
            })
            .unwrap();
        receive.await.unwrap().map_err(Into::into)
    }
}

fn fetched<T>(content: Result<T, &str>) -> Fetched<T> {
    Fetched {
        content: content.map_err(str::to_owned),
        origin: None,
    }
}

struct ControlledChannel {
    /// The account it identifies, within the `controlled` protocol.
    account: &'static str,
    updates: Mutex<mpsc::Receiver<Vec<Update>>>,
    polls: mpsc::UnboundedSender<Value>,
    sends: mpsc::UnboundedSender<Send>,
    fetches: mpsc::UnboundedSender<Fetch<Vec<u8>>>,
    quotes: mpsc::UnboundedSender<Fetch<Vec<ChannelQuotedMessage>>>,
    names: mpsc::UnboundedSender<Fetch<String>>,
    conversations_enabled: AtomicBool,
    conversation_attempts: AtomicU32,
    opens: mpsc::UnboundedSender<OpenConversation>,
    closes: mpsc::UnboundedSender<CloseConversation>,
    sent: AtomicU32,
    pacing: std::sync::Mutex<Option<enco_kernel::ChannelPacingGap>>,
    invalid_state: Mutex<Option<Option<Value>>>,
    split_failure: AtomicBool,
    split_lines: AtomicBool,
    split_called: tokio::sync::Notify,
    menu_failure: AtomicBool,
    menu_scopes: Mutex<Vec<(bool, bool)>>,
    activity_enabled: AtomicBool,
    activities: mpsc::UnboundedSender<Activity>,
    presences: mpsc::UnboundedSender<String>,
    answers: Mutex<Vec<(String, Option<String>)>>,
    answer_notify: tokio::sync::Notify,
    acknowledgment: Mutex<Option<oneshot::Receiver<()>>>,
    receive_failure: Mutex<Option<Fault>>,
    receive_failed: tokio::sync::Notify,
}

#[async_trait]
impl Adapter for ControlledChannel {
    fn identity(&self) -> Identity {
        Identity {
            protocol: "controlled".into(),
            account: self.account.into(),
            facts: Value::Null,
        }
    }
    fn pacing(&self) -> Option<enco_kernel::ChannelPacingGap> {
        *self.pacing.lock().unwrap()
    }
    async fn receive(
        &self,
        mut protocol: Option<Value>,
        readings: mpsc::UnboundedSender<ChannelReading>,
        stop: tokio_util::sync::CancellationToken,
    ) -> Result<(), ChannelCallError> {
        loop {
            self.polls
                .send(protocol.clone().unwrap_or(Value::Null))
                .unwrap();
            let mut invalid = self.invalid_state.lock().await;
            if invalid.as_ref() == Some(&protocol) {
                *invalid = None;
                let (accepted, done) = oneshot::channel();
                readings
                    .send(ChannelReading::Reset {
                        failure: Failure {
                            code: code::CHANNEL_INVALID_STATE.into(),
                            message: "this mapper no longer reads the stored state".into(),
                            retryable: false,
                        },
                        accepted,
                    })
                    .unwrap();
                tokio::select! { _ = stop.cancelled() => return Ok(()), _ = done => {} }
                protocol = None;
                continue;
            }
            drop(invalid);
            let updates = tokio::select! { _ = stop.cancelled() => return Ok(()), updates = async { self.updates.lock().await.recv().await.unwrap() } => updates };
            if let Some(error) = self.receive_failure.lock().await.take() {
                self.receive_failed.notify_one();
                return Err(error.into());
            }
            if let Some(last) = updates.last() {
                protocol = Some(last.protocol.clone());
            }
            let messages = updates
                .into_iter()
                .map(|update| ChannelMessage {
                    key: update.key,
                    origin: update.origin,
                    input: update.input,
                })
                .collect();
            let (accepted, done) = oneshot::channel();
            let (ack, acknowledged) = oneshot::channel();
            if let Some(gate) = self.acknowledgment.lock().await.take() {
                tokio::spawn(async move {
                    gate.await.unwrap();
                    let _ = ack.send(());
                });
            } else {
                ack.send(()).unwrap();
            }
            readings
                .send(ChannelReading::Batch {
                    messages,
                    protocol: protocol.clone(),
                    accepted: Some(accepted),
                    acknowledged,
                })
                .unwrap();
            tokio::select! { _ = stop.cancelled() => return Ok(()), _ = done => {} }
        }
    }
    async fn fetch_file(&self, locator: &str) -> Result<Fetched<Vec<u8>>, ChannelCallError> {
        Fetch::ask(&self.fetches, locator).await
    }
    async fn fetch_quote(
        &self,
        locator: &str,
    ) -> Result<Fetched<Vec<ChannelQuotedMessage>>, ChannelCallError> {
        Fetch::ask(&self.quotes, locator).await
    }
    async fn fetch_conversation_name(
        &self,
        locator: &str,
    ) -> Result<Fetched<String>, ChannelCallError> {
        Fetch::ask(&self.names, locator).await
    }
    async fn open_conversation(
        &self,
        beside: &str,
        session: &[String],
    ) -> Result<Option<String>, ChannelCallError> {
        self.conversation_attempts.fetch_add(1, Ordering::SeqCst);
        if !self.conversations_enabled.load(Ordering::SeqCst) {
            return Ok(None);
        }
        let (result, receive) = oneshot::channel();
        self.opens
            .send(OpenConversation {
                beside: beside.into(),
                session: session.to_vec(),
                result,
            })
            .unwrap();
        receive.await.unwrap().map_err(Into::into)
    }
    async fn close_conversation(&self, target: &str) -> Result<(), ChannelCallError> {
        let (result, receive) = oneshot::channel();
        self.closes
            .send(CloseConversation {
                target: target.into(),
                result,
            })
            .unwrap();
        receive.await.unwrap().map_err(Into::into)
    }
    async fn split(
        &self,
        message: Outgoing<FileData>,
    ) -> Result<Vec<Outgoing<FileData>>, ChannelCallError> {
        self.split_called.notify_one();
        if self.split_failure.load(Ordering::SeqCst) {
            return Err(Fault {
                failure: Failure {
                    code: code::PLUGIN_TRAP.into(),
                    message: "split trapped before sending".into(),
                    retryable: false,
                },
                unknown: false,
                fatal: true,
                retry_after: None,
                origin: None,
            }
            .into());
        }
        if self.split_lines.load(Ordering::SeqCst) && message.file.is_none() {
            Ok(message
                .text
                .lines()
                .map(|text| Outgoing {
                    text: text.into(),
                    file: None,
                })
                .collect())
        } else {
            Ok(vec![message])
        }
    }
    async fn send(
        &self,
        target: &str,
        message: &Outgoing<FileData>,
    ) -> Result<ChannelSent, ChannelCallError> {
        let (result, receive) = oneshot::channel();
        let id = format!("sent-{}", self.sent.fetch_add(1, Ordering::SeqCst));
        self.sends
            .send(Send {
                target: target.into(),
                text: message.text.clone(),
                file: message.file.clone(),
                id: id.clone(),
                result,
            })
            .unwrap();
        receive
            .await
            .unwrap()
            .map(|()| ChannelSent {
                message: Some(id),
                origin: origin(),
            })
            .map_err(Into::into)
    }
    async fn commands(&self, commands: &[ChannelCommand]) -> Result<(), ChannelCallError> {
        *self.menu_scopes.lock().await = commands
            .iter()
            .map(|command| (command.direct, command.group))
            .collect();
        if self.menu_failure.load(Ordering::SeqCst) {
            return Err(lost_response().into());
        }
        Ok(())
    }
    async fn respond(&self, handle: &str, text: Option<&str>) -> Result<(), ChannelCallError> {
        self.answers
            .lock()
            .await
            .push((handle.into(), text.map(str::to_owned)));
        self.answer_notify.notify_one();
        Ok(())
    }
    async fn activity(
        &self,
        target: &str,
        replies_here: bool,
        shown: Option<&str>,
        update: &ChannelActivityUpdate,
    ) -> Result<Option<ChannelSent>, ChannelCallError> {
        if !self.activity_enabled.load(Ordering::SeqCst) {
            return Ok(None);
        }
        let (result, done) = oneshot::channel();
        self.activities
            .send(Activity {
                target: target.into(),
                shown: shown.map(str::to_owned),
                replies_here,
                update: update.clone(),
                result,
            })
            .unwrap();
        done.await
            .unwrap()
            .map(|message| {
                Some(ChannelSent {
                    message,
                    origin: origin(),
                })
            })
            .map_err(Into::into)
    }
    async fn presence(&self, target: &str, _: &ChannelActivity) -> Result<(), ChannelCallError> {
        // Tests that do not watch presence drop its receiver.
        let _ = self.presences.send(target.into());
        Ok(())
    }
}

/// A node with a controlled adapter: the test feeds its updates and observes its polls and sends.
struct Harness {
    kernel: Arc<Kernel>,
    store: Arc<FullNodeStore>,
    adapter: Arc<ControlledChannel>,
    updates: mpsc::Sender<Vec<Update>>,
    polling: mpsc::UnboundedReceiver<Value>,
    sending: mpsc::UnboundedReceiver<Send>,
    fetching: mpsc::UnboundedReceiver<Fetch<Vec<u8>>>,
    quoting: mpsc::UnboundedReceiver<Fetch<Vec<ChannelQuotedMessage>>>,
    naming: mpsc::UnboundedReceiver<Fetch<String>>,
    opening: mpsc::UnboundedReceiver<OpenConversation>,
    closing: mpsc::UnboundedReceiver<CloseConversation>,
    activity: mpsc::UnboundedReceiver<Activity>,
    presence: mpsc::UnboundedReceiver<String>,
}

async fn harness(root: &Path, provider: Arc<ScriptedProvider>) -> Harness {
    let (kernel, store) = kernel(root, provider).await;
    controlled(kernel, store)
}

struct Traffic {
    adapter: Arc<ControlledChannel>,
    updates: mpsc::Sender<Vec<Update>>,
    polling: mpsc::UnboundedReceiver<Value>,
    sending: mpsc::UnboundedReceiver<Send>,
    fetching: mpsc::UnboundedReceiver<Fetch<Vec<u8>>>,
    quoting: mpsc::UnboundedReceiver<Fetch<Vec<ChannelQuotedMessage>>>,
    naming: mpsc::UnboundedReceiver<Fetch<String>>,
    opening: mpsc::UnboundedReceiver<OpenConversation>,
    closing: mpsc::UnboundedReceiver<CloseConversation>,
    activity: mpsc::UnboundedReceiver<Activity>,
    presence: mpsc::UnboundedReceiver<String>,
}
fn traffic() -> Traffic {
    traffic_of("bot")
}
/// The traffic of a connection that identifies `account`.
fn traffic_of(account: &'static str) -> Traffic {
    let (updates, rx) = mpsc::channel(4);
    let (polls, polling) = mpsc::unbounded_channel();
    let (sends, sending) = mpsc::unbounded_channel();
    let (fetches, fetching) = mpsc::unbounded_channel();
    let (quotes, quoting) = mpsc::unbounded_channel();
    let (names, naming) = mpsc::unbounded_channel();
    let (opens, opening) = mpsc::unbounded_channel();
    let (closes, closing) = mpsc::unbounded_channel();
    let (activities, activity) = mpsc::unbounded_channel();
    let (presences, presence) = mpsc::unbounded_channel();
    let adapter = Arc::new(ControlledChannel {
        account,
        updates: Mutex::new(rx),
        polls,
        sends,
        fetches,
        quotes,
        names,
        opens,
        closes,
        conversations_enabled: AtomicBool::new(false),
        conversation_attempts: AtomicU32::new(0),
        sent: AtomicU32::new(0),
        pacing: std::sync::Mutex::new(None),
        invalid_state: Mutex::new(None),
        split_failure: AtomicBool::new(false),
        split_lines: AtomicBool::new(false),
        split_called: tokio::sync::Notify::new(),
        menu_failure: AtomicBool::new(false),
        menu_scopes: Mutex::new(Vec::new()),
        activity_enabled: AtomicBool::new(false),
        activities,
        presences,
        answers: Mutex::new(Vec::new()),
        answer_notify: tokio::sync::Notify::new(),
        acknowledgment: Mutex::new(None),
        receive_failure: Mutex::new(None),
        receive_failed: tokio::sync::Notify::new(),
    });
    Traffic {
        adapter,
        updates,
        polling,
        sending,
        fetching,
        quoting,
        naming,
        opening,
        closing,
        activity,
        presence,
    }
}

fn controlled(kernel: impl Into<Arc<Kernel>>, store: Arc<FullNodeStore>) -> Harness {
    let Traffic {
        adapter,
        updates,
        polling,
        sending,
        fetching,
        quoting,
        naming,
        opening,
        closing,
        activity,
        presence,
    } = traffic();
    Harness {
        kernel: kernel.into(),
        store,
        adapter,
        updates,
        polling,
        sending,
        fetching,
        quoting,
        naming,
        opening,
        closing,
        activity,
        presence,
    }
}

fn settings() -> ConnectionSettings {
    ConnectionSettings {
        plugin: "fixture".parse().unwrap(),
        base_url: "http://localhost".parse().unwrap(),
        owner: "owner".into(),
        nodes: Nodes::try_from(vec![NODE.parse().unwrap()]).unwrap(),
        secrets: Default::default(),
        context: 0,
        group_profile: None,
        private_realms: Default::default(),
        show_children: true,
        name: "controlled".into(),
    }
}
fn node_overview(
    kernel: &Arc<Kernel>,
    store: &Arc<FullNodeStore>,
) -> enco_host::status::NodeOverview {
    enco_host::status::NodeOverview::new(
        enco_host::status::HostBuild {
            version: "test-version".into(),
            revision: "test-revision".into(),
        },
        kernel.clone(),
        store.clone(),
    )
}

fn start(
    kernel: &Arc<Kernel>,
    store: &Arc<FullNodeStore>,
    adapter: &Arc<ControlledChannel>,
) -> Channel {
    start_with(kernel, store, adapter, settings())
}
fn start_with(
    kernel: &Arc<Kernel>,
    store: &Arc<FullNodeStore>,
    adapter: &Arc<ControlledChannel>,
    settings: ConnectionSettings,
) -> Channel {
    Channel::start(
        kernel.clone(),
        adapter.clone(),
        settings,
        *kernel
            .registry()
            .view()
            .exports
            .active()
            .find(|active| active.name.as_ref() == "fixture")
            .unwrap()
            .code,
        Arc::new(enco_host::SystemClock),
        node_overview(kernel, store),
    )
}

/// Wait until `entries` tell that the Session has begun a Round. What it takes from then on is for
/// a later one, which answers it by itself.
async fn until_a_round_begins(entries: &mut LogReader) {
    let begun = async {
        let begins = |entry: &Entry| matches!(entry.body, EntryBody::RoundStarted { .. });
        while !begins(&entries.next().await.unwrap().unwrap()) {}
    };
    tokio::time::timeout(Duration::from_secs(10), begun)
        .await
        .unwrap();
}

/// The inputs that `session` has consumed, in order.
async fn consumed(kernel: &Kernel, session: SessionId) -> Vec<Event> {
    let log = kernel.log(session, None).await.unwrap().into_iter();
    log.filter_map(|entry| match entry.body {
        EntryBody::EventConsumed { event } => Some(event),
        _ => None,
    })
    .collect()
}

async fn receive<T>(receiver: &mut mpsc::UnboundedReceiver<T>) -> T {
    tokio::time::timeout(Duration::from_secs(10), receiver.recv())
        .await
        .unwrap()
        .unwrap()
}

/// The owner's message in `chat`; the protocol's ID for it is its offset.
fn update(offset: u32, action: Action) -> Update {
    Update {
        key: EventId::new().to_string(),
        origin: origin(),
        protocol: json!(offset),
        input: Input {
            conversation: "chat".into(),
            realm: None,
            conversation_name: None,
            message: offset.to_string(),
            sender: Some("owner".into()),
            sender_name: Some("Owner".into()),
            addressed: true,
            reply_to: None,
            respond: None,
            direct: true,
            action,
        },
    }
}

fn origin() -> MappingOrigin {
    MappingOrigin {
        call: ContentHash::of(b"controlled response"),
        index: 0,
    }
}

fn limited() -> Fault {
    Fault {
        failure: Failure {
            code: "rate_limited".into(),
            message: "wait".into(),
            retryable: true,
        },
        unknown: false,
        fatal: false,
        retry_after: Some(Duration::from_secs(8)),
        origin: None,
    }
}

/// A send whose response was lost, so the service may or may not have delivered it.
fn lost_response() -> Fault {
    Fault {
        failure: Failure {
            code: "connection_lost".into(),
            message: "response was lost".into(),
            retryable: true,
        },
        unknown: true,
        fatal: false,
        retry_after: None,
        origin: None,
    }
}

#[tokio::test]
async fn connection_accepts_while_sending_and_preserves_unknown_outcomes_across_restart() {
    let dir = tempfile::tempdir().unwrap();
    let markdown = "```rust\nlet x = 1;\n```\n\n# Second";
    let provider = ScriptedProvider::new(vec![
        reply("first"),
        reply(markdown),
        calls(vec![call("message_send", r#"{"text":"cli progress"}"#)]),
        reply("cli only"),
    ]);
    let mut h = harness(dir.path(), provider.clone()).await;
    let channel = start(&h.kernel, &h.store, &h.adapter);
    assert_eq!(receive(&mut h.polling).await, Value::Null);
    let mut foreign = update(0, Action::Message("unauthorized".into()));
    foreign.input.sender = Some("another user".into());
    let mut group = update(0, Action::Message("group input".into()));
    group.input.direct = false;
    group.input.addressed = false;
    h.updates
        .send(vec![
            foreign,
            group,
            update(1, Action::Message("hello".into())),
        ])
        .await
        .unwrap();
    assert_eq!(receive(&mut h.polling).await, json!(1));
    let first = receive(&mut h.sending).await;
    assert_eq!((&*first.target, &*first.text), ("chat", "first"));
    let before_send = h
        .kernel
        .connection("controlled:bot")
        .await
        .unwrap()
        .unwrap();
    assert!(!before_send["sending"].is_null());

    // The previous send remains in flight while input is accepted and its cursor committed.
    h.updates
        .send(vec![
            update(2, Action::Message("again".into())),
            update(2, Action::SelectSession("work".into())),
        ])
        .await
        .unwrap();
    assert_eq!(receive(&mut h.polling).await, json!(2));
    first.result.send(Err(lost_response())).unwrap();
    let switched = receive(&mut h.sending).await;
    assert_eq!(switched.text, "Switched to work.");
    switched.result.send(Ok(())).unwrap();
    let second = receive(&mut h.sending).await;
    assert_eq!(second.text, format!("[main]\n\n{markdown}"));
    second.result.send(Ok(())).unwrap();
    // A command receipt follows the completed logical delivery, without asking the model.
    h.updates
        .send(vec![update(3, Action::Sessions)])
        .await
        .unwrap();
    assert_eq!(receive(&mut h.polling).await, json!(3));
    receive(&mut h.sending).await.result.send(Ok(())).unwrap();
    channel.shutdown().await.unwrap();
    let failures = channel.status().await.unwrap().recent_failures;
    assert_eq!(failures.len(), 1);
    assert!(
        matches!(&failures[0].settlement.outcome, Settlement::Unknown { failure } if !failure.retryable)
    );
    let session = h.kernel.open_session("main").await.unwrap();
    assert_eq!(failures[0].settlement.delivery.session, session.id);
    let log = h.kernel.log(session.id, None).await.unwrap();
    assert!(
        log.iter()
            .any(|entry| entry.pos == failures[0].settlement.delivery.pos
                && matches!(
                    entry.body,
                    EntryBody::RoundEnded {
                        end: RoundEnd::Replied,
                        ..
                    }
                ))
    );
    assert_eq!(provider.requests.lock().unwrap().len(), 2);

    // Reopening retains the failure while processed replies are not sent again.
    let channel = start(&h.kernel, &h.store, &h.adapter);
    assert_eq!(receive(&mut h.polling).await, json!(3));
    let mut entries = h.kernel.subscribe(session.id).await.unwrap();
    h.kernel
        .submit(session.id, EventId::new(), "local".into(), Vec::new())
        .await
        .unwrap();
    finish(&mut entries).await;
    h.updates
        .send(vec![update(4, Action::Sessions)])
        .await
        .unwrap();
    assert_eq!(receive(&mut h.polling).await, json!(4));
    let receipt = receive(&mut h.sending).await;
    assert_eq!(receipt.text, "- main\n- **work** (current)");
    receipt.result.send(Ok(())).unwrap();
    channel.shutdown().await.unwrap();
    assert_eq!(
        serde_json::to_value(channel.status().await.unwrap().recent_failures).unwrap(),
        serde_json::to_value(failures).unwrap()
    );
    h.kernel.shutdown().await.unwrap();
}

#[tokio::test]
async fn a_delivery_left_unsettled_by_a_crash_is_recorded_as_unknown_on_restart() {
    let dir = tempfile::tempdir().unwrap();
    let provider = ScriptedProvider::new(vec![reply("first"), reply("cli only")]);
    let Harness {
        kernel,
        store,
        adapter,
        updates,
        mut polling,
        mut sending,
        ..
    } = harness(dir.path(), provider).await;
    // An earlier delivery whose outcome is unknown; shutdown settles it.
    let channel = start(&kernel, &store, &adapter);
    receive(&mut polling).await;
    updates
        .send(vec![update(1, Action::Message("hello".into()))])
        .await
        .unwrap();
    receive(&mut polling).await;
    receive(&mut sending)
        .await
        .result
        .send(Err(lost_response()))
        .unwrap();
    channel.shutdown().await.unwrap();
    let session = kernel.open_session("main").await.unwrap();
    let mut entries = kernel.subscribe(session.id).await.unwrap();
    kernel
        .submit(session.id, EventId::new(), "local".into(), Vec::new())
        .await
        .unwrap();
    finish(&mut entries).await;

    // Seed the exact durable start left by a process that died before a final receipt.
    let pos = kernel
        .log(session.id, None)
        .await
        .unwrap()
        .into_iter()
        .rev()
        .find_map(|e| matches!(e.body, EntryBody::RunEnded { .. }).then_some(e.pos))
        .unwrap();
    let mut state = kernel.connection("controlled:bot").await.unwrap().unwrap();
    state["sending"] = json!(Delivery {
        session: session.id,
        pos,
        target: "chat".into()
    });
    store
        .accept(
            &[],
            Some(&ConnectionWrite {
                key: "controlled:bot".into(),
                state,
                settlement: None,
                update: None,
            }),
        )
        .await
        .unwrap();
    let channel = start(&kernel, &store, &adapter);
    assert_eq!(receive(&mut polling).await, json!(1));
    let status = channel.status().await.unwrap();
    assert_eq!(status.recent_failures.len(), 2);
    assert!(
        matches!(&status.recent_failures[0].settlement.outcome, Settlement::Unknown { failure } if failure.code == code::INTERRUPTED)
    );
    channel.shutdown().await.unwrap();
    kernel.shutdown().await.unwrap();
}

#[tokio::test]
async fn a_fatal_send_failure_stops_the_connection_as_status() {
    let dir = tempfile::tempdir().unwrap();
    let Harness {
        kernel,
        store,
        adapter,
        updates,
        mut polling,
        mut sending,
        ..
    } = harness(dir.path(), ScriptedProvider::new(vec![])).await;
    let channel = start(&kernel, &store, &adapter);
    receive(&mut polling).await;
    // An operational failure, whether observed before or during shutdown, is status, not a shutdown error.
    updates
        .send(vec![update(1, Action::Sessions)])
        .await
        .unwrap();
    assert_eq!(receive(&mut polling).await, json!(1));
    receive(&mut sending)
        .await
        .result
        .send(Err(Fault {
            failure: Failure {
                code: "channel.http.401".into(),
                message: "credentials rejected".into(),
                retryable: false,
            },
            unknown: false,
            fatal: true,
            retry_after: None,
            origin: None,
        }))
        .unwrap();
    channel.shutdown().await.unwrap();
    let status = channel.status().await.unwrap();
    assert!(matches!(
        status.state,
        ChannelState::Stopped { failure: Some(failure) } if failure.reason.contains("channel.http.401")
    ));
    assert!(status.recent_failures.is_empty()); // Command receipts never become Log deliveries.
    kernel.shutdown().await.unwrap();
}

const PNG: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 4, 0,
    0, 0, 181, 28, 12, 2, 0, 0, 0, 11, 73, 68, 65, 84, 120, 218, 99, 252, 255, 31, 0, 3, 3, 2, 0,
    239, 163, 175, 75, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

fn photo() -> Action {
    Action::Message(MessageContent {
        quote: None,
        text: "caption".into(),
        attachments: vec![Attachment {
            name: "photo".into(),
            locator: "file-id".into(),
        }],
        unviewable: Vec::new(),
    })
}

#[tokio::test]
async fn attachments_are_authorized_before_fetch_and_retry_after_the_committed_prefix() {
    let dir = tempfile::tempdir().unwrap();
    let provider = ScriptedProvider::new(vec![
        reply("seed"),
        reply("first"),
        reply("image"),
        reply("unavailable"),
    ]);
    let Harness {
        kernel,
        store,
        adapter,
        updates,
        mut polling,
        mut sending,
        mut fetching,
        ..
    } = harness(dir.path(), provider).await;
    // Heard from before the first message comes, so no Round of it is missed.
    let session = kernel.open_session("main").await.unwrap().id;
    let mut entries = kernel.subscribe(session).await.unwrap();
    let channel = start(&kernel, &store, &adapter);
    receive(&mut polling).await;
    updates
        .send(vec![update(0, Action::Message("seed".into()))])
        .await
        .unwrap();
    receive(&mut polling).await;
    until_a_round_begins(&mut entries).await;
    let mut foreign = update(1, photo());
    foreign.input.sender = Some("stranger".into());
    updates
        .send(vec![
            foreign,
            update(2, Action::Message("first".into())),
            update(3, photo()),
        ])
        .await
        .unwrap();
    let fetch = receive(&mut fetching).await;
    assert_eq!(fetch.locator, "file-id");
    // A pending download leaves the connection free to deliver an earlier Round.
    let delivery = receive(&mut sending).await;
    assert_eq!(delivery.text, "seed");
    delivery.result.send(Ok(())).unwrap();
    let mut error = lost_response();
    error.retry_after = Some(Duration::ZERO);
    fetch.result.send(Err(error)).unwrap();
    receive(&mut sending).await.result.send(Ok(())).unwrap();
    let bytes = PNG.to_vec();
    receive(&mut fetching)
        .await
        .result
        .send(Ok(fetched(Ok(bytes.clone()))))
        .unwrap();
    assert_eq!(receive(&mut polling).await, json!(3));
    receive(&mut sending).await.result.send(Ok(())).unwrap();

    updates.send(vec![update(4, photo())]).await.unwrap();
    receive(&mut fetching)
        .await
        .result
        .send(Ok(fetched(Err("getFile returned HTTP 403"))))
        .unwrap();
    assert_eq!(receive(&mut polling).await, json!(4));
    receive(&mut sending).await.result.send(Ok(())).unwrap();
    channel.shutdown().await.unwrap();
    let events = consumed(&kernel, session).await;
    assert_eq!(events.len(), 4);
    let EventBody::UserMessage {
        text,
        attachments,
        unviewable,
        ..
    } = &events[2].body
    else {
        panic!("expected owner message")
    };
    assert_eq!(text, "caption");
    assert!(unviewable.is_empty());
    let [enco_core::Attachment::Image(image)] = attachments.as_slice() else {
        panic!("expected image")
    };
    assert_eq!(store.get_blob(&image.content).await.unwrap(), bytes);
    let EventBody::UserMessage {
        attachments,
        unviewable,
        ..
    } = &events[3].body
    else {
        panic!("expected owner message")
    };
    assert!(attachments.is_empty());
    assert!(
        matches!(&unviewable[0].reason, UnviewableReason::Unavailable(reason) if reason.contains("403"))
    );
    kernel.shutdown().await.unwrap();
}

#[tokio::test]
async fn a_receiver_failure_keeps_its_protocol_reason_when_the_preparation_queue_closes() {
    let dir = tempfile::tempdir().unwrap();
    let Harness {
        kernel,
        store,
        adapter,
        updates,
        mut polling,
        ..
    } = harness(dir.path(), ScriptedProvider::new(vec![])).await;
    let channel = start(&kernel, &store, &adapter);
    receive(&mut polling).await;
    *adapter.receive_failure.lock().await = Some(Fault {
        failure: Failure {
            code: "gateway.4014".into(),
            message: "Message Content intent is disabled".into(),
            retryable: false,
        },
        unknown: false,
        fatal: true,
        retry_after: None,
        origin: None,
    });
    updates.send(Vec::new()).await.unwrap();
    adapter.receive_failed.notified().await;
    channel.shutdown().await.unwrap();
    assert!(matches!(
        channel.status().await.unwrap().state,
        ChannelState::Stopped { failure: Some(failure) }
            if failure.reason.contains("gateway.4014")
                && failure.reason.contains("Message Content intent is disabled")
    ));
    kernel.shutdown().await.unwrap();
}

fn quoted_message(
    sender: &str,
    name: &str,
    text: &str,
    attachments: Vec<Attachment>,
) -> ChannelQuotedMessage {
    ChannelQuotedMessage {
        depth: 0,
        sender: Some(sender.into()),
        sender_name: Some(name.into()),
        conversation_name: None,
        sent_at: None,
        text: text.into(),
        attachments,
        unviewable: Vec::new(),
    }
}

#[tokio::test]
async fn fetched_quotes_record_identity_attachments_and_fetch_origin_with_the_event() {
    let dir = tempfile::tempdir().unwrap();
    let Harness {
        kernel,
        store,
        adapter,
        updates,
        mut polling,
        mut sending,
        mut fetching,
        mut quoting,
        ..
    } = harness(dir.path(), ScriptedProvider::new(vec![reply("done")])).await;
    let channel = start(&kernel, &store, &adapter);
    receive(&mut polling).await;
    let content = MessageContent {
        text: "what is in this picture?".into(),
        attachments: Vec::new(),
        unviewable: Vec::new(),
        quote: Some(enco_kernel::ChannelQuote {
            kind: QuoteKind::Reply,
            messages: enco_kernel::ChannelQuoted::Fetch("replied-message".into()),
        }),
    };
    updates
        .send(vec![update(1, Action::Message(content))])
        .await
        .unwrap();
    let quote_read = receive(&mut quoting).await;
    assert_eq!(quote_read.locator, "replied-message");
    let origin = MappingOrigin {
        call: ContentHash::of(b"quoted response"),
        index: 0,
    };
    quote_read
        .result
        .send(Ok(Fetched {
            origin: Some(origin),
            content: Ok(vec![
                quoted_message(
                    "owner",
                    "Original owner name",
                    "a picture",
                    vec![Attachment {
                        name: "photo".into(),
                        locator: "quoted-image".into(),
                    }],
                ),
                quoted_message("bot", "Bot", "my earlier answer", Vec::new()),
            ]),
        }))
        .unwrap();
    let image_read = receive(&mut fetching).await;
    assert_eq!(image_read.locator, "quoted-image");
    image_read
        .result
        .send(Ok(fetched(Ok(PNG.to_vec()))))
        .unwrap();
    assert_eq!(receive(&mut polling).await, json!(1));
    receive(&mut sending).await.result.send(Ok(())).unwrap();
    channel.shutdown().await.unwrap();
    let session = kernel.open_session("main").await.unwrap();
    let events = consumed(&kernel, session.id).await;
    let event = events.into_iter().next().unwrap();
    let EventBody::UserMessage {
        quote: Some(quote), ..
    } = &event.body
    else {
        panic!("quoted input expected")
    };
    assert_eq!(quote.fetched, Some(origin));
    let Quoted::Messages(messages) = &quote.messages else {
        panic!("quoted messages expected")
    };
    assert!(messages[0].owner && !messages[0].yours);
    assert!(!messages[1].owner && messages[1].yours);
    assert_eq!(messages[0].text, "a picture");
    let enco_core::Attachment::Image(quoted_image) = &messages[0].attachments[0] else {
        panic!("expected image")
    };
    assert_eq!(store.get_blob(&quoted_image.content).await.unwrap(), PNG);
    assert!(
        event
            .canonical_message()
            .parts
            .iter()
            .any(|part| matches!(part, Part::Image(image) if image == quoted_image))
    );
    kernel.shutdown().await.unwrap();
}

/// Holds a Session's Round while its context is gathered, so a test can act mid-Run.
pub(super) struct Gate {
    pub armed: AtomicBool,
    pub entered: tokio::sync::Notify,
    pub release: tokio::sync::Notify,
    session: &'static str,
}

impl Gate {
    pub fn new(session: &'static str) -> Arc<Self> {
        Arc::new(Self {
            armed: AtomicBool::new(true),
            entered: tokio::sync::Notify::new(),
            release: tokio::sync::Notify::new(),
            session,
        })
    }
}

#[async_trait]
impl ContextSource for Gate {
    async fn contribute(&self, query: &ContextQuery) -> Result<OfferedMemories, ContextError> {
        if query.session.name.as_str() == self.session && self.armed.swap(false, Ordering::SeqCst) {
            self.entered.notify_one();
            tokio::select! {
                () = query.cancel.cancelled() => {},
                () = self.release.notified() => {},
            }
        }
        Ok(OfferedMemories::default())
    }
}
