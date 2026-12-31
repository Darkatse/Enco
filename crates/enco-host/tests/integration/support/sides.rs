//! The nodes of one Space as a scene drives them: what the models of each are asked, and what the
//! owner does there. Every request to a model waits for the test.
#![expect(clippy::unwrap_used, reason = "test helpers fail by panicking")]
use super::{
    space::{self, Node, PATIENCE},
    *,
};
use enco_host::link::Apart;
use rusqlite::Connection;
use serde_json::{Value, json};
use tokio::sync::mpsc;

/// What a model is asked, in order.
pub type Prompts = mpsc::UnboundedReceiver<Prompt>;

/// A node with what its models are asked.
pub struct Side {
    pub node: Node,
    pub prompts: Prompts,
    /// What the model `worker` is asked, which only a test that configures it does.
    pub backup: Prompts,
    /// Requests that arrived while the test waited for another.
    pub held: Vec<Prompt>,
}

/// A provider that puts every request in a queue, and the queues of its two models.
pub fn provider() -> (Arc<ProviderQueues>, [Prompts; 2]) {
    let [(send, prompts), (send_backup, backup)] =
        [mpsc::unbounded_channel(), mpsc::unbounded_channel()];
    let queues = [
        ("fixture".to_owned(), send),
        ("worker".to_owned(), send_backup),
    ];
    (
        Arc::new(ProviderQueues(HashMap::from(queues))),
        [prompts, backup],
    )
}

impl Side {
    pub fn new(node: Node, [prompts, backup]: [Prompts; 2]) -> Self {
        Self {
            node,
            prompts,
            backup,
            held: Vec::new(),
        }
    }

    /// The next request with `text` in one of its messages.
    pub async fn asked(&mut self, text: &str) -> Prompt {
        if let Some(at) = self.held.iter().position(|prompt| prompt.contains(text)) {
            return self.held.remove(at);
        }
        let found = async {
            loop {
                let prompt = self.prompts.recv().await.unwrap();
                if prompt.contains(text) {
                    return prompt;
                }
                self.held.push(prompt);
            }
        };
        tokio::time::timeout(PATIENCE, found).await.unwrap()
    }

    /// Whether a model of the node was asked anything that the test has not taken.
    pub fn is_asked(&mut self) -> bool {
        self.held.extend(self.prompts.try_recv());
        !self.held.is_empty()
    }

    pub async fn open(&self, name: &str) -> SessionRecord {
        self.node.kernel.open_session(name).await.unwrap()
    }

    /// Have the owner say `text` to `session` on this node.
    pub async fn say(&self, session: SessionId, text: &str) {
        let said = self
            .node
            .kernel
            .submit(session, EventId::new(), text.into(), Vec::new());
        assert_eq!(said.await.unwrap(), Accepted::New);
    }

    /// Have the owner take the tree of `root` over on this node; the time of the last thing here,
    /// from which it goes on.
    pub async fn take_over(&self, root: &str) -> Option<DateTime<Utc>> {
        let taken = self.node.kernel.take_over(CommandId::new(), root);
        let (_, came_to) = taken.await.unwrap();
        let Takeover::Done { until, .. } = came_to else {
            panic!("{came_to:?}")
        };
        until
    }

    /// Have the owner ask the root `session` to go to the node `to`.
    pub async fn roam(&self, session: SessionId, to: &str) {
        let root = self.node.kernel.session(session).await.unwrap();
        let to = to.parse().unwrap();
        let asked = self.node.kernel.roam(&root, &to, EventId::new());
        assert_eq!(asked.await.unwrap().to.name, to);
    }

    pub async fn log(&self, session: SessionId) -> Vec<Entry> {
        self.node.store.log(session, None).await.unwrap()
    }

    /// What `session` is doing here; none while another node holds it.
    pub async fn state_here(&self, session: SessionId) -> Option<ActorState> {
        let mut here = sessions_here(&self.node.kernel).await.into_iter();
        here.find_map(|(record, state)| (record.id == session).then_some(state))
    }

    /// What `session`, which this node holds, is doing.
    pub async fn state(&self, session: SessionId) -> ActorState {
        self.state_here(session).await.unwrap()
    }

    /// Wait until `reached` holds of what `session` is doing here.
    pub async fn until(&self, session: SessionId, reached: impl Fn(&ActorState) -> bool) {
        let waiting = async {
            while !self
                .state_here(session)
                .await
                .as_ref()
                .is_some_and(&reached)
            {
                // A pause rather than a yield, so the time of a test that stopped the clock goes
                // on.
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        tokio::time::timeout(PATIENCE, waiting).await.unwrap();
    }

    /// Wait until the Log of `session` has an entry for which `found` holds, as this node has it.
    pub async fn until_logged(
        &self,
        session: SessionId,
        found: impl Fn(&EntryBody) -> bool,
    ) -> Entry {
        let mut changes = self.node.store.log_changes();
        let waiting = async {
            loop {
                let log = space::log_if_known(&self.node, session).await;
                let mut log = log.into_iter().flatten();
                if let Some(entry) = log.find(|entry| found(&entry.body)) {
                    return entry;
                }
                changes.wait_for(session).await;
            }
        };
        tokio::time::timeout(PATIENCE, waiting).await.unwrap()
    }

    /// Start the node again from its home; its models are asked in a new queue.
    pub async fn restart(self, mesh: &Mesh, meanwhile: impl FnOnce()) -> Self {
        let home = self.node.stop().await;
        meanwhile();
        let (provider, prompts) = provider();
        Self::new(space::start(mesh, home, provider).await, prompts)
    }
}

pub async fn two_nodes() -> (Mesh, Side, Side) {
    let [(first, first_asked), (second, second_asked)] = [provider(), provider()];
    let (mesh, first, second) = space::two_nodes(first, second).await;
    let first = Side::new(first, first_asked);
    (mesh, first, Side::new(second, second_asked))
}

/// Have both nodes run with the configuration `document`.
pub async fn configure(first: &Side, second: &Side, document: &serde_json::Value) {
    space::write_configuration(&first.node, document);
    space::apply(&first.node).await;
    space::caught_up(&second.node, &first.node).await;
}

/// Have the database of `side` refuse what `what` names, until the trigger is dropped.
pub fn refuse(side: &Side, what: &str) -> Connection {
    refusing(side.node.root(), what)
}

pub async fn stop(sides: [Side; 2]) {
    for side in sides {
        side.node.stop().await;
    }
}

pub fn send(to: &str, text: &str) -> ToolCall {
    let arguments = serde_json::json!({"to": to, "text": text, "profile": "default"});
    call("session_send", &arguments.to_string())
}

pub fn go(to: &str) -> ToolCall {
    let arguments = serde_json::json!({ "node": to });
    call("self_roam", &arguments.to_string())
}

pub fn arrived(body: &EntryBody) -> bool {
    matches!(body, EntryBody::HolderChanged { .. })
}

/// The Runs that `log` records the start of.
pub fn runs(log: &[Entry]) -> Vec<RunId> {
    let runs = log.iter().filter_map(|entry| match entry.body {
        EntryBody::RunStarted { run } => Some(run),
        _ => None,
    });
    runs.collect()
}

/// Part both ways the nodes `a` and `b` ask each other.
pub fn apart(mesh: &Mesh, [a, b]: [NodeId; 2]) {
    mesh.part(a, b, Apart::Dialing { failed: None });
    mesh.part(b, a, Apart::Dialing { failed: None });
}

pub fn is_idle(state: &ActorState) -> bool {
    matches!(state, ActorState::Idle)
}

pub fn leaving(state: &ActorState) -> bool {
    matches!(state, ActorState::Leaving { .. })
}

/// Have the tree of `main` leave `second` for `first`, up to the first thing it asks of `first`
/// once it stands still, which stops before `first` gets it. The last thing done in the tree is
/// `last`, what the model tells its child.
///
/// With an answer from the child that waits for its parent, it asks `first` to take that, and
/// otherwise whether it can hold the tree.
pub async fn about_to_ask(
    mesh: &Mesh,
    first: &Side,
    second: &mut Side,
    main: SessionId,
    last: Result<Completion, Failure>,
) -> Arc<Pause> {
    first.node.follows(&second.node).await;
    second.say(main, "work on it").await;
    let delegated = calls(vec![send("research", "look into it")]);
    second.asked("work on it").await.respond(delegated);
    second.asked("work on it").await.respond(reply("waiting"));
    let child_asked = second.asked("look into it").await;
    second.roam(main, "first").await;
    second.until(main, leaving).await;
    let [there, here] = [first, second].map(|side| side.node.store.member().node);
    let asks = mesh.pause_request(here, there);
    child_asked.respond(last);
    tokio::time::timeout(PATIENCE, asks.reached.notified())
        .await
        .unwrap();
    asks
}

/// As [`about_to_ask`], up to the request for the change of holder, once `first` said that it can
/// hold the tree; the child is between two Rounds.
pub async fn about_to_change(
    mesh: &Mesh,
    first: &Side,
    second: &mut Side,
    main: SessionId,
) -> Arc<Pause> {
    let last = calls(vec![call("schedule_list", "{}")]);
    let asks = about_to_ask(mesh, first, second, main, last).await;
    let [there, here] = [first, second].map(|side| side.node.store.member().node);
    let changes = mesh.pause_request(here, there);
    asks.resume.notify_one();
    tokio::time::timeout(PATIENCE, changes.reached.notified())
        .await
        .unwrap();
    changes
}

/// The first request to a model of either side that has `text` in it, with the side that got it.
pub async fn asked_at<'a>(mut sides: [&'a mut Side; 2], text: &str) -> (&'a mut Side, Prompt) {
    for _ in 0..240 {
        for side in &mut sides {
            let arrived = std::iter::from_fn(|| side.prompts.try_recv().ok());
            side.held.extend(arrived);
        }
        let asked = |side: &Side| side.held.iter().position(|prompt| prompt.contains(text));
        let found = sides
            .iter()
            .enumerate()
            .find_map(|(which, side)| Some((which, asked(side)?)));
        if let Some((which, at)) = found {
            let [one, other] = sides;
            let side = if which == 0 { one } else { other };
            let prompt = side.held.remove(at);
            return (side, prompt);
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    panic!("no model was asked {text}")
}

/// A call of `tool` with `arguments` that names the node `second`.
pub fn there(tool: &str, mut arguments: Value) -> ToolCall {
    arguments["node"] = "second".into();
    call(tool, &arguments.to_string())
}

pub fn workspace(side: &Side) -> PathBuf {
    side.node.root().join("workspace")
}

/// How `log` settles `call`: the outcome with the text the model reads.
pub fn settled<'a>(log: &'a [Entry], call: &ToolCall) -> (&'a Settlement, &'a str) {
    let mut settled = log.iter().filter_map(|entry| match &entry.body {
        EntryBody::ToolCallSettled {
            call: settled,
            result: StoredOutcome {
                outcome, content, ..
            },
            ..
        } if *settled == call.id => Some((outcome, content.as_str())),
        _ => None,
    });
    settled.next().unwrap()
}

/// Whether an entry settles `call`.
pub fn settles(call: &ToolCall) -> impl Fn(&EntryBody) -> bool {
    let id = call.id;
    move |body| matches!(body, EntryBody::ToolCallSettled { call, .. } if *call == id)
}

/// Have the next request of `side` with `text` answered by a call that names `node`, which
/// introduces itself instead of running it; the request after that, whose calls run there.
pub async fn introduced(side: &mut Side, node: &str, text: &str) -> Prompt {
    let look = call("fs_list", &json!({"path": ".", "node": node}).to_string());
    side.asked(text).await.respond(calls(vec![look]));
    side.asked(text).await
}

/// A named pipe at `path`, which a call can hold open.
pub fn pipe(path: &Path) {
    let made = std::process::Command::new("mkfifo").arg(path).status();
    assert!(made.unwrap().success());
}

/// Do `blocking` on a thread of its own, within the time a test gives anything.
pub async fn within<T: Send + 'static>(blocking: impl FnOnce() -> T + Send + 'static) -> T {
    let done = tokio::task::spawn_blocking(blocking);
    tokio::time::timeout(PATIENCE, done).await.unwrap().unwrap()
}
