//! A tree goes from one node to another and goes on there, or stays where it is and says why. Two
//! nodes over a mesh, with a kernel each; every request to a model waits for the test.
#![expect(clippy::unwrap_used, reason = "test helpers fail by panicking")]
use crate::support::{
    space,
    space::{Node, PATIENCE, followed, mend, part},
    *,
};
use enco_core::*;
use enco_host::link::Apart;
use enco_kernel::*;
use std::{collections::HashMap, sync::Arc, time::Duration};
use tokio::sync::mpsc;

/// What a model is asked, in order.
type Prompts = mpsc::UnboundedReceiver<Prompt>;

/// A node with what its models are asked.
struct Side {
    node: Node,
    prompts: Prompts,
    /// What the model `worker` is asked, which only a test that configures it does.
    backup: Prompts,
    /// Requests that arrived while the test waited for another.
    held: Vec<Prompt>,
}

/// A provider that puts every request in a queue, and the queues of its two models.
fn provider() -> (Arc<ProviderQueues>, [Prompts; 2]) {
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
    fn new(node: Node, [prompts, backup]: [Prompts; 2]) -> Self {
        Self {
            node,
            prompts,
            backup,
            held: Vec::new(),
        }
    }

    /// The next request with `text` in one of its messages.
    async fn asked(&mut self, text: &str) -> Prompt {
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
    fn is_asked(&mut self) -> bool {
        self.held.extend(self.prompts.try_recv());
        !self.held.is_empty()
    }

    async fn open(&self, name: &str) -> SessionRecord {
        self.node.kernel.open_session(name).await.unwrap()
    }

    /// Have the owner say `text` to `session` on this node.
    async fn say(&self, session: SessionId, text: &str) {
        let said = self
            .node
            .kernel
            .submit(session, EventId::new(), text.into(), Vec::new());
        assert_eq!(said.await.unwrap(), Accepted::New);
    }

    /// Have the owner ask the root `session` to go to the node `to`.
    async fn roam(&self, session: SessionId, to: &str) {
        let root = self.node.kernel.session(session).await.unwrap();
        let to = to.parse().unwrap();
        let asked = self.node.kernel.roam(&root, &to, EventId::new());
        assert_eq!(asked.await.unwrap().to.name, to);
    }

    async fn log(&self, session: SessionId) -> Vec<Entry> {
        self.node.store.log(session, None).await.unwrap()
    }

    /// What `session` is doing here; none while another node holds it.
    async fn state_here(&self, session: SessionId) -> Option<ActorState> {
        let mut here = sessions_here(&self.node.kernel).await.into_iter();
        here.find_map(|(record, state)| (record.id == session).then_some(state))
    }

    /// What `session`, which this node holds, is doing.
    async fn state(&self, session: SessionId) -> ActorState {
        self.state_here(session).await.unwrap()
    }

    /// Wait until `reached` holds of what `session` is doing here.
    async fn until(&self, session: SessionId, reached: impl Fn(&ActorState) -> bool) {
        let waiting = async {
            while !self
                .state_here(session)
                .await
                .as_ref()
                .is_some_and(&reached)
            {
                tokio::task::yield_now().await;
            }
        };
        tokio::time::timeout(PATIENCE, waiting).await.unwrap();
    }

    /// Wait until the Log of `session` has an entry for which `found` holds, as this node has it.
    async fn until_logged(&self, session: SessionId, found: impl Fn(&EntryBody) -> bool) -> Entry {
        let mut changes = self.node.store.log_changes();
        let waiting = async {
            loop {
                let log = self.log(session).await;
                if let Some(entry) = log.into_iter().find(|entry| found(&entry.body)) {
                    return entry;
                }
                changes.wait_for(session).await;
            }
        };
        tokio::time::timeout(PATIENCE, waiting).await.unwrap()
    }

    /// Start the node again from its home; its models are asked in a new queue.
    async fn restart(self, mesh: &Mesh, meanwhile: impl FnOnce()) -> Self {
        let home = self.node.stop().await;
        meanwhile();
        let (provider, prompts) = provider();
        Self::new(space::start(mesh, home, provider).await, prompts)
    }
}

async fn two_nodes() -> (Mesh, Side, Side) {
    let [(first, first_asked), (second, second_asked)] = [provider(), provider()];
    let (mesh, first, second) = space::two_nodes(first, second).await;
    let first = Side::new(first, first_asked);
    (mesh, first, Side::new(second, second_asked))
}

/// Have both nodes run with the configuration `document`.
async fn configure(first: &Side, second: &Side, document: &serde_json::Value) {
    space::write_configuration(&first.node, document);
    space::apply(&first.node).await;
    space::caught_up(&second.node, &first.node).await;
}

async fn stop(sides: [Side; 2]) {
    for side in sides {
        side.node.stop().await;
    }
}

fn send(to: &str, text: &str) -> ToolCall {
    let arguments = serde_json::json!({"to": to, "text": text, "profile": "default"});
    call("session_send", &arguments.to_string())
}

fn go(to: &str) -> ToolCall {
    let arguments = serde_json::json!({ "node": to });
    call("self_roam", &arguments.to_string())
}

fn arrived(body: &EntryBody) -> bool {
    matches!(body, EntryBody::HolderChanged { .. })
}

fn leaving(state: &ActorState) -> bool {
    matches!(state, ActorState::Leaving { .. })
}

/// The Runs that `log` records the start of.
fn runs(log: &[Entry]) -> Vec<RunId> {
    let runs = log.iter().filter_map(|entry| match entry.body {
        EntryBody::RunStarted { run } => Some(run),
        _ => None,
    });
    runs.collect()
}

/// Why each roam of `log` that did not get there did not.
fn failures(log: &[Entry]) -> Vec<RoamFailure> {
    let failures = log.iter().filter_map(|entry| match &entry.body {
        EntryBody::RoamFailed { failure, .. } => Some(failure.clone()),
        _ => None,
    });
    failures.collect()
}

/// The Agent goes to another node in the middle of a task, and its Run goes on there. What its
/// child answered as the tree was about to leave is there with it: the first request made there has
/// the answer. Every Session of the tree writes once that it is on another node now, and works
/// there in that node's directory; one created there writes nothing of the kind.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_task_goes_on_where_its_agent_went() {
    let (_mesh, mut first, mut second) = two_nodes().await;
    let main = second.open("main").await;
    first.node.follows(&second.node).await;
    second.say(main.id, "work on it").await;
    let delegated = calls(vec![send("research", "look into it")]);
    second.asked("work on it").await.respond(delegated);
    let child_asked = second.asked("look into it").await;
    let research = second.node.kernel.find_session("main/research").await;
    let research = research.unwrap();
    let decided = calls(vec![go("first")]);
    second.asked("work on it").await.respond(decided);

    // The tree waits for the child to finish its step, and starts nothing meanwhile.
    second.until(main.id, leaving).await;
    assert_eq!(second.state(research.id).await, ActorState::Running);
    child_asked.respond(reply("found it"));

    let there = first.asked("work on it").await;
    assert!(there.contains("found it"), "the answer came after the tree");
    let went = second.log(main.id).await;
    let text = |entry: &Entry| match &entry.body {
        EntryBody::ToolCallSettled {
            content,
            action: Some(CallAction::Roam { .. }),
            ..
        } => Some(content.clone()),
        _ => None,
    };
    assert_eq!(
        went.iter().find_map(text).unwrap(),
        "You leave for `first` once this turn ends and your child Sessions have finished the step they are in."
    );
    there.respond(calls(vec![send("notes", "write it down")]));
    let notes = first.asked("write it down").await;
    first.asked("work on it").await.respond(reply("done"));
    first
        .until_logged(main.id, |body| matches!(body, EntryBody::RunEnded { .. }))
        .await;
    notes.respond(reply("written"));
    first.asked("written").await.respond(reply("done"));
    first
        .until(main.id, |state| *state == ActorState::Idle)
        .await;

    let log = first.log(main.id).await;
    assert_eq!(runs(&log)[..1], runs(&went)[..]);
    let workspace = first.node.root().join("workspace");
    for (session, times) in [("main", 1), ("main/research", 1), ("main/notes", 0)] {
        let session = first.node.kernel.find_session(session).await.unwrap();
        let log = first.log(session.id).await;
        let changes: Vec<_> = log.iter().filter(|entry| arrived(&entry.body)).collect();
        assert_eq!(changes.len(), times, "{}", session.name);
        assert_eq!(session.working_dir.path(), workspace, "{}", session.name);
    }
    assert_eq!(research.binding.node, second.node.store.member().node);
    // The node it left follows it from there.
    followed(&second.node, &first.node).await;
    assert!(!second.is_asked());
    stop([second, first]).await;
}

/// A child that waits for its turn as the tree leaves has written nothing yet. It goes along with
/// the task it was given: it writes that it is on another node now before it takes the task there.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_child_that_waited_for_its_turn_gets_it_where_the_tree_went() {
    let (_mesh, mut first, mut second) = two_nodes().await;
    let mut document = configuration();
    document["run"] = serde_json::json!({"max_concurrent_children": 1});
    configure(&first, &second, &document).await;
    let main = second.open("main").await;
    first.node.follows(&second.node).await;
    second.say(main.id, "work on it").await;
    let delegated = calls(vec![send("research", "look into it")]);
    second.asked("work on it").await.respond(delegated);
    let child_asked = second.asked("look into it").await;
    let delegated = calls(vec![send("notes", "write it down")]);
    second.asked("work on it").await.respond(delegated);
    second.asked("work on it").await.respond(reply("waiting"));
    let notes = second.node.kernel.find_session("main/notes").await;
    let notes = notes.unwrap().id;
    second
        .until(notes, |state| *state == ActorState::Waiting { position: 1 })
        .await;
    first.roam(main.id, "first").await;
    second.until(main.id, leaving).await;
    child_asked.respond(reply("found it"));

    first.asked("write it down").await.respond(reply("written"));
    let log = first.log(notes).await;
    assert!(arrived(&log[0].body));
    assert_eq!(log.iter().filter(|entry| arrived(&entry.body)).count(), 1);
    let notes = first.node.kernel.session(notes).await.unwrap();
    assert_eq!(
        notes.working_dir.path(),
        first.node.root().join("workspace")
    );
    stop([second, first]).await;
}

/// The Sessions of a tree that went and came back are served by new actors, whatever became of
/// those before: one that a failure stopped in the middle of a request goes along, its Round is
/// closed where it arrives, and it answers there and here again.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_tree_that_came_back_answers_in_every_session() {
    let (_mesh, mut first, mut second) = two_nodes().await;
    let main = second.open("main").await;
    first.node.follows(&second.node).await;
    second.say(main.id, "work on it").await;
    let delegated = calls(vec![send("research", "look into it")]);
    second.asked("work on it").await.respond(delegated);
    second.asked("work on it").await.respond(reply("waiting"));
    let child_asked = second.asked("look into it").await;
    let research = second.node.kernel.find_session("main/research").await;
    let research = research.unwrap().id;
    let database = rusqlite::Connection::open(second.node.root().join("enco.db")).unwrap();
    let refuse = format!(
        "CREATE TRIGGER refuse BEFORE INSERT ON log WHEN NEW.session_id='{research}'
         BEGIN SELECT RAISE(FAIL, 'refused'); END"
    );
    database.execute_batch(&refuse).unwrap();
    child_asked.respond(reply("found it"));
    second
        .until(research, |state| {
            matches!(state, ActorState::Stopped { .. })
        })
        .await;
    database.execute_batch("DROP TRIGGER refuse").unwrap();

    // A stopped Session does nothing, so the tree does not wait for it.
    first.roam(main.id, "first").await;
    first.until_logged(research, arrived).await;
    let interrupted = |body: &EntryBody| {
        matches!(
            body,
            EntryBody::RunEnded {
                end: RunEnd::Interrupted,
                ..
            }
        )
    };
    let log = first.log(research).await;
    let ended = log.iter().position(|entry| interrupted(&entry.body));
    let here = log.iter().position(|entry| arrived(&entry.body));
    assert!(ended.unwrap() < here.unwrap());
    // Its parent hears how the Run it waited for ended.
    first.asked("work on it").await.respond(reply("noted"));
    first.say(research, "try again").await;
    first.asked("try again").await.respond(reply("found it"));

    second.roam(main.id, "second").await;
    let back = |body: &EntryBody| matches!(body, EntryBody::HolderChanged { to, .. } if to.name.as_str() == "second");
    second.until_logged(research, back).await;
    second.say(research, "and again").await;
    second.asked("and again").await.respond(reply("found it"));
    // Between the two nodes the numbers go on, and the hold is another.
    let positions: Vec<_> = second.log(research).await.iter().map(|e| e.pos).collect();
    let seqs = positions.iter().map(|pos| pos.seq.0);
    assert!(seqs.eq(1..=positions.len() as u64));
    assert_eq!(positions.last().unwrap().epoch, Epoch(3));
    stop([second, first]).await;
}

/// A halt that comes while the root waits for its tree supersedes the roam: nothing leaves, and the
/// tree goes on where it is.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_halt_before_the_tree_leaves_keeps_it() {
    let (_mesh, first, mut second) = two_nodes().await;
    let main = second.open("main").await;
    first.node.follows(&second.node).await;
    second.say(main.id, "work on it").await;
    let delegated = calls(vec![send("research", "look into it")]);
    second.asked("work on it").await.respond(delegated);
    let child_asked = second.asked("look into it").await;
    second.asked("work on it").await.respond(reply("waiting"));
    first.roam(main.id, "first").await;
    second.until(main.id, leaving).await;

    let halted = stopped_here(second.node.kernel.halt(main.id).await.unwrap());
    assert_eq!(halted.sessions.len(), 2);
    assert!(halted.halt_pending.is_empty());
    drop(child_asked);
    assert_eq!(second.state(main.id).await, ActorState::Idle);
    second.say(main.id, "go on").await;
    second.asked("go on").await.respond(reply("here"));
    let started = |entry: &Entry| matches!(entry.body, EntryBody::RoamStarted { .. });
    let log = second.log(main.id).await;
    assert!(!log.iter().any(started));
    assert_eq!(failures(&log), []);
    stop([second, first]).await;
}

/// While the root waits for its tree, a Session in the middle archives one below it: the one below
/// takes its halt, the archive is done, and the tree leaves.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_child_archived_as_the_tree_leaves_stops_and_the_tree_goes() {
    let (_mesh, first, mut second) = two_nodes().await;
    let mut document = configuration();
    document["run"] = serde_json::json!({"max_depth": 2});
    configure(&first, &second, &document).await;
    let main = second.open("main").await;
    first.node.follows(&second.node).await;
    second.say(main.id, "work on it").await;
    let delegated = calls(vec![send("research", "look into it")]);
    second.asked("work on it").await.respond(delegated);
    second.asked("work on it").await.respond(reply("waiting"));
    let delegated = calls(vec![send("sources", "find sources")]);
    second.asked("look into it").await.respond(delegated);
    let research_asked = second.asked("look into it").await;
    let sources_asked = second.asked("find sources").await;
    let sources = second
        .node
        .kernel
        .find_session("main/research/sources")
        .await;
    let sources = sources.unwrap().id;
    first.roam(main.id, "first").await;
    second.until(main.id, leaving).await;

    let archive = call("session_archive", r#"{"session":"sources"}"#);
    research_asked.respond(calls(vec![archive]));
    first.until_logged(main.id, arrived).await;
    drop(sources_asked);
    let archived = first.node.kernel.session(sources).await.unwrap();
    assert!(archived.archived_at.is_some());
    assert!(archived.log_ended);
    stop([second, first]).await;
}

/// Part both ways the nodes `a` and `b` ask each other.
fn apart(mesh: &Mesh, [a, b]: [NodeId; 2]) {
    mesh.part(a, b, Apart::Dialing { failed: None });
    mesh.part(b, a, Apart::Dialing { failed: None });
}

/// Have the tree of `main` leave `second` for `first`, up to the first thing it asks of `first`
/// once it stands still, which stops before `first` gets it. The last thing done in the tree is
/// `last`, what the model tells its child.
///
/// With an answer from the child that waits for its parent, it asks `first` to take that, and
/// otherwise whether it can hold the tree.
async fn about_to_ask(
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
async fn about_to_change(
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

/// What waited for the tree as it left is at the other node before the tree is: a child's last
/// answer is read there, though the node that gave it never hears that the tree went.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_answer_that_waited_goes_ahead_of_the_tree() {
    let (mesh, mut first, mut second) = two_nodes().await;
    let main = second.open("main").await;
    let ahead = about_to_ask(&mesh, &first, &mut second, main.id, reply("found it")).await;
    let [there, here] = [&first, &second].map(|side| side.node.store.member().node);
    mesh.part(there, here, Apart::Dialing { failed: None });
    ahead.resume.notify_one();
    let asked = first.asked("found it").await;
    assert!(leaving(&second.state(main.id).await));
    asked.respond(reply("done"));
    first
        .until(main.id, |state| *state == ActorState::Idle)
        .await;
    mend(&mesh, &first.node, &second.node);
    followed(&second.node, &first.node).await;
    stop([second, first]).await;
}

/// The change of holder never reached the control plane, and the node that asked for it restarts
/// out of its reach: the tree stands still there, for the change may have taken effect. In reach
/// again, the change is withdrawn, and the tree goes on where it is and says why.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_tree_whose_change_was_lost_goes_on_where_it_was() {
    let (mesh, mut first, mut second) = two_nodes().await;
    let main = second.open("main").await;
    let _lost = about_to_change(&mesh, &first, &mut second, main.id).await;
    let nodes = [&first, &second].map(|side| side.node.store.member().node);
    let mut second = second.restart(&mesh, || apart(&mesh, nodes)).await;
    second.until(main.id, leaving).await;
    second.say(main.id, "are you there").await;
    assert!(leaving(&second.state(main.id).await));

    mend(&mesh, &first.node, &second.node);
    let answered = second.asked("are you there").await;
    let log = second.log(main.id).await;
    assert_eq!(failures(&log), [RoamFailure::Restarted]);
    let at = |found: &dyn Fn(&EntryBody) -> bool| log.iter().position(|entry| found(&entry.body));
    let stayed = at(&|body| matches!(body, EntryBody::RoamFailed { .. }));
    let took = at(&|body| {
        let event = body.consumed();
        event.is_some_and(|event| event.canonical_message().joined_text() == "are you there")
    });
    assert!(stayed.unwrap() < took.unwrap());
    answered.respond(reply("still here"));
    second
        .until(main.id, |state| *state == ActorState::Idle)
        .await;
    followed(&first.node, &second.node).await;
    assert!(!first.is_asked());
    stop([second, first]).await;
}

/// The change of holder took effect and its node never heard so: the tree goes on where it went,
/// also a Run its child was in, and stands still where it was, over a restart too, until that node
/// hears and follows.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_tree_that_left_unheard_goes_on_only_where_it_went() {
    let (mesh, mut first, mut second) = two_nodes().await;
    let main = second.open("main").await;
    let change = about_to_change(&mesh, &first, &mut second, main.id).await;
    let nodes = [&first, &second].map(|side| side.node.store.member().node);
    let [there, here] = nodes;
    mesh.part(there, here, Apart::Dialing { failed: None });
    change.resume.notify_one();
    first.until_logged(main.id, arrived).await;
    let child_asked = first.asked("look into it").await;
    assert!(leaving(&second.state(main.id).await));

    let mut second = second.restart(&mesh, || apart(&mesh, nodes)).await;
    second.until(main.id, leaving).await;
    child_asked.respond(reply("found it"));
    first.asked("found it").await.respond(reply("done"));
    first
        .until(main.id, |state| *state == ActorState::Idle)
        .await;

    mend(&mesh, &first.node, &second.node);
    followed(&second.node, &first.node).await;
    let there = second.node.store.elsewhere(main.id).await.unwrap().unwrap();
    assert_eq!(there.holder.name.as_str(), "first");
    let research = second.node.kernel.find_session("main/research").await;
    assert_eq!(runs(&second.log(research.unwrap().id).await).len(), 1);
    assert_eq!(failures(&second.log(main.id).await), []);
    assert!(!second.is_asked());
    stop([second, first]).await;
}

/// The node a tree went to stops before the tree's Sessions wrote that they are there: started
/// again, they write it, and the Run that the Agent went in goes on.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_tree_whose_arrival_was_cut_short_goes_on_where_it_went() {
    let (mesh, first, mut second) = two_nodes().await;
    let main = second.open("main").await;
    first.node.follows(&second.node).await;
    let database = rusqlite::Connection::open(first.node.root().join("enco.db")).unwrap();
    let refuse = "CREATE TRIGGER refuse BEFORE INSERT ON log WHEN NEW.epoch=2
                  BEGIN SELECT RAISE(FAIL, 'refused'); END";
    database.execute_batch(refuse).unwrap();
    second.say(main.id, "work on it").await;
    let decided = calls(vec![go("first")]);
    second.asked("work on it").await.respond(decided);
    first
        .until(main.id, |state| matches!(state, ActorState::Stopped { .. }))
        .await;
    let again = || database.execute_batch("DROP TRIGGER refuse").unwrap();
    let mut first = first.restart(&mesh, again).await;
    first.asked("work on it").await.respond(reply("done"));
    let log = first.log(main.id).await;
    assert_eq!(runs(&log).len(), 1);
    assert_eq!(log.iter().filter(|entry| arrived(&entry.body)).count(), 1);
    stop([second, first]).await;
}

/// A root's Log that cannot be read does not tell whether its tree went to another node, which may
/// be going on with it: every Session of the tree stops and says so, and no child is archived. The
/// root is, for its archive writes nothing to the tree.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_tree_that_may_be_elsewhere_is_left_as_it_is() {
    let (mesh, first, mut second) = two_nodes().await;
    let main = second.open("main").await;
    second.say(main.id, "work on it").await;
    let delegated = calls(vec![send("research", "look into it")]);
    second.asked("work on it").await.respond(delegated);
    second.asked("work on it").await.respond(reply("waiting"));
    second
        .asked("look into it")
        .await
        .respond(reply("found it"));
    second.asked("found it").await.respond(reply("done"));
    second
        .until(main.id, |state| *state == ActorState::Idle)
        .await;
    let research = second.node.kernel.find_session("main/research").await;
    let research = research.unwrap().id;
    let database = second.node.root().join("enco.db");
    let damage = || {
        let unreadable = format!(
            "INSERT INTO log(session_id,epoch,seq,at,body)
             SELECT session_id,epoch,MAX(seq)+1,at,'{{\"kind\":\"future_record\"}}' FROM log
             WHERE session_id='{}'",
            main.id
        );
        let database = rusqlite::Connection::open(database).unwrap();
        database.execute_batch(&unreadable).unwrap();
    };
    let second = second.restart(&mesh, damage).await;
    for session in [main.id, research] {
        second
            .until(session, |state| matches!(state, ActorState::Stopped { .. }))
            .await;
    }
    let refused = second.node.kernel.archive("main/research").await;
    assert!(matches!(refused, Err(KernelError::SessionStopped(session, _)) if session == research));
    stopped_here(second.node.kernel.archive("main").await.unwrap());
    stop([second, first]).await;
}

/// Have the store of `side` refuse the entry that says that a root is leaving; returns its database.
fn refuse_to_leave(side: &Side) -> rusqlite::Connection {
    let database = rusqlite::Connection::open(side.node.root().join("enco.db")).unwrap();
    let refuse = "CREATE TRIGGER refuse BEFORE INSERT ON log
                  WHEN json_extract(NEW.body,'$.kind')='roam_started'
                  BEGIN SELECT RAISE(FAIL, 'refused'); END";
    database.execute_batch(refuse).unwrap();
    database
}

/// A root that a failure stops as its tree leaves can no longer say whether the tree left: every
/// Session of the tree stops and says so, and whoever waits for one of them is answered. Enco
/// started again reads from the root's Log that the tree is still there, and it goes on.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_tree_whose_root_fails_as_it_leaves_stops_until_a_restart() {
    let (mesh, mut first, mut second) = two_nodes().await;
    let main = second.open("main").await;
    first.node.follows(&second.node).await;
    second.say(main.id, "work on it").await;
    let delegated = calls(vec![send("research", "look into it")]);
    second.asked("work on it").await.respond(delegated);
    second.asked("work on it").await.respond(reply("waiting"));
    let child_asked = second.asked("look into it").await;
    let database = refuse_to_leave(&second);
    second.roam(main.id, "first").await;
    second.until(main.id, leaving).await;
    child_asked.respond(calls(vec![call("schedule_list", "{}")]));

    let research = second.node.kernel.find_session("main/research").await;
    let research = research.unwrap().id;
    for (session, why) in [
        (main.id, "refused"),
        (
            research,
            "its root stopped as the tree was leaving for `first`",
        ),
    ] {
        let stopped = |state: &ActorState| matches!(state, ActorState::Stopped { reason } if reason.contains(why));
        second.until(session, stopped).await;
    }
    let refused = second.node.kernel.archive("main/research").await;
    assert!(matches!(refused, Err(KernelError::SessionStopped(session, _)) if session == research));
    let halted = tokio::time::timeout(PATIENCE, second.node.kernel.halt(main.id)).await;
    let halted = stopped_here(halted.unwrap().unwrap());
    assert_eq!(halted.halt_pending.len(), 2);

    let again = || database.execute_batch("DROP TRIGGER refuse").unwrap();
    let mut second = second.restart(&mesh, again).await;
    second.say(main.id, "are you there").await;
    let answered = second.asked("are you there").await;
    assert_eq!(
        failures(&second.log(main.id).await),
        [RoamFailure::Restarted]
    );
    answered.respond(reply("still here"));
    second
        .until(main.id, |state| *state == ActorState::Idle)
        .await;
    assert!(!first.is_asked());
    stop([second, first]).await;
}

/// A child that waits for its turn stops with the rest of its tree, though another tree still has
/// the slot it waits for.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_child_that_waits_for_its_turn_stops_with_its_tree() {
    let (_mesh, first, mut second) = two_nodes().await;
    let mut document = configuration();
    document["run"] = serde_json::json!({"max_concurrent_children": 1});
    configure(&first, &second, &document).await;
    let (main, other) = (second.open("main").await, second.open("other").await);
    first.node.follows(&second.node).await;
    for (root, said, child, task) in [
        (&other, "work on it", "research", "look into it"),
        (&main, "sum it up", "notes", "write it down"),
    ] {
        second.say(root.id, said).await;
        let delegated = calls(vec![send(child, task)]);
        second.asked(said).await.respond(delegated);
        second.asked(said).await.respond(reply("waiting"));
    }
    let child_asked = second.asked("look into it").await;
    let notes = second.node.kernel.find_session("main/notes").await;
    let notes = notes.unwrap().id;
    second
        .until(notes, |state| *state == ActorState::Waiting { position: 1 })
        .await;
    let _database = refuse_to_leave(&second);
    second.roam(main.id, "first").await;

    second
        .until(notes, |state| matches!(state, ActorState::Stopped { .. }))
        .await;
    let kernel = &second.node.kernel;
    let refused = kernel.submit(notes, EventId::new(), "one more".into(), Vec::new());
    assert!(
        matches!(refused.await, Err(KernelError::SessionStopped(session, _)) if session == notes)
    );
    child_asked.respond(reply("found it"));
    second.asked("found it").await.respond(reply("thanks"));
    stop([second, first]).await;
}

/// A node that stopped while its tree was only about to leave never asked for the change of holder,
/// so it needs no one to go on: started again out of reach, it says that the tree stayed and
/// answers.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_tree_that_had_not_left_goes_on_out_of_reach() {
    let (mesh, first, mut second) = two_nodes().await;
    let main = second.open("main").await;
    first.node.follows(&second.node).await;
    second.say(main.id, "work on it").await;
    let delegated = calls(vec![send("research", "look into it")]);
    second.asked("work on it").await.respond(delegated);
    second.asked("work on it").await.respond(reply("waiting"));
    let _asked = second.asked("look into it").await;
    second.roam(main.id, "first").await;
    second.until(main.id, leaving).await;
    let nodes = [&first, &second].map(|side| side.node.store.member().node);
    let mut second = second.restart(&mesh, || apart(&mesh, nodes)).await;
    second.say(main.id, "are you there").await;
    let answered = second.asked("are you there").await;
    assert_eq!(
        failures(&second.log(main.id).await),
        [RoamFailure::Restarted]
    );
    answered.respond(reply("still here"));
    second
        .until(main.id, |state| *state == ActorState::Idle)
        .await;
    stop([second, first]).await;
}

/// What the last tool call in `log` answered.
fn answer(log: &[Entry]) -> &str {
    let answers = log.iter().rev().find_map(|entry| match &entry.body {
        EntryBody::ToolCallSettled { content, .. } => Some(content.as_str()),
        _ => None,
    });
    answers.unwrap()
}

/// A tree that cannot go stays without having paused, and says why: to the Agent as its call fails,
/// and in the root's Log when the owner asked.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_tree_that_cannot_go_stays_and_says_why() {
    let (mesh, mut first, mut second) = two_nodes().await;
    let (main, notes) = (first.open("main").await, second.open("notes").await);
    first.node.follows(&second.node).await;
    second.node.follows(&first.node).await;
    part(&mesh, &first.node, &second.node);
    let leader: NodeName = "first".parse().unwrap();
    for (side, root, to, obstacle, said) in [
        (
            &mut first,
            main.id,
            "second",
            RoamObstacle::NotConnected,
            "You cannot get to `second` now: `first` is not connected with it.",
        ),
        (
            &mut second,
            notes.id,
            "first",
            RoamObstacle::LeaderNotConnected { leader },
            "You cannot leave `second` now: it is not connected with `first`, which keeps track of where you are.",
        ),
    ] {
        side.roam(root, to).await;
        let failed = |body: &EntryBody| matches!(body, EntryBody::RoamFailed { .. });
        side.until_logged(root, failed).await;
        side.say(root, "go there").await;
        side.asked("go there").await.respond(calls(vec![go(to)]));
        side.asked("go there").await.respond(reply("no way"));
        let log = side.log(root).await;
        assert_eq!(failures(&log), [obstacle.into()]);
        assert!(answer(&log).ends_with(said), "{}", answer(&log));
        let started = |entry: &Entry| matches!(entry.body, EntryBody::RoamStarted { .. });
        assert!(!log.iter().any(started));
    }
    mend(&mesh, &first.node, &second.node);

    for (to, said) in [
        ("second", "You are already on `second`."),
        (
            "nowhere",
            "Your Space has no node named `nowhere`. Its other node is `first`.",
        ),
    ] {
        second.say(notes.id, "go there").await;
        second.asked("go there").await.respond(calls(vec![go(to)]));
        second.asked("go there").await.respond(reply("no way"));
        let log = second.log(notes.id).await;
        assert!(answer(&log).ends_with(said), "{}", answer(&log));
    }

    let mut document = configuration();
    document["endpoint"]["reply"]["nodes"] = serde_json::json!(["second"]);
    configure(&first, &second, &document).await;
    second.say(notes.id, "go there").await;
    let asked = second.asked("go there").await;
    asked.respond(calls(vec![go("first")]));
    second.asked("go there").await.respond(reply("no way"));
    assert!(answer(&second.log(notes.id).await).ends_with(
        "You could not work on `first`: none of the reply models of profile `default` is available there."
    ));

    let kernel = &second.node.kernel;
    let nowhere = "nowhere".parse().unwrap();
    let refused = kernel.roam(&notes, &nowhere, EventId::new()).await;
    assert_eq!(
        refused.unwrap_err().to_string(),
        "the Space has no node named `nowhere`; its nodes are `first` and `second`"
    );
    stop([second, first]).await;
}

/// Have both nodes run with `document` and the profile `local`, which only `second` can use: its
/// reply model is `worker` there.
async fn configure_local(first: &Side, second: &mut Side, mut document: serde_json::Value) {
    document["endpoint"]["local"] = document["endpoint"]["reply"].clone();
    document["endpoint"]["local"]["model"] = "worker".into();
    document["endpoint"]["local"]["nodes"] = serde_json::json!(["second"]);
    document["profile"]["local"] =
        serde_json::json!({"reply": ["local"], "compaction": ["compaction"]});
    space::write_configuration(&first.node, &document);
    space::apply(&first.node).await;
    // Only the node that calls the new endpoint tries it before it runs with it.
    let tried = async { second.backup.recv().await.unwrap().respond(reply("OK")) };
    tokio::join!(space::caught_up(&second.node, &first.node), tried);
}

/// Whether a tree can go is asked of the tree that goes: a child created as the tree was about to
/// pause keeps it when no reply model of its profile is available where the others could work.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_child_created_as_the_tree_pauses_counts_among_those_that_go() {
    let (_mesh, mut first, mut second) = two_nodes().await;
    let mut document = configuration();
    document["run"] = serde_json::json!({"max_depth": 2});
    configure_local(&first, &mut second, document).await;
    let main = second.open("main").await;
    first.node.follows(&second.node).await;
    second.say(main.id, "work on it").await;
    let delegated = calls(vec![send("research", "look into it")]);
    second.asked("work on it").await.respond(delegated);
    second.asked("work on it").await.respond(reply("waiting"));
    let child_asked = second.asked("look into it").await;
    second.roam(main.id, "first").await;
    second.until(main.id, leaving).await;
    let helper =
        serde_json::json!({"to": "helper", "text": "use what is here", "profile": "local"});
    let helper = call("session_send", &helper.to_string());
    child_asked.respond(calls(vec![helper]));

    let failed = |body: &EntryBody| matches!(body, EntryBody::RoamFailed { .. });
    second.until_logged(main.id, failed).await;
    let unusable = RoamObstacle::NoReplyModel {
        session: "main/research/helper".parse().unwrap(),
        profile: "local".parse().unwrap(),
    };
    assert_eq!(
        failures(&second.log(main.id).await),
        [RoamFailure::from(unusable)]
    );
    let helped = tokio::time::timeout(PATIENCE, second.backup.recv()).await;
    let helped = helped.unwrap().unwrap();
    assert!(helped.contains("use what is here"));
    helped.respond(reply("done"));
    assert!(!first.is_asked());
    stop([second, first]).await;
}

/// The node a tree is to go to has a command that changes the profile of its root, and the holder
/// does not have it yet. No reply model of the new profile is available at that node, so the tree
/// stays, and answers with the new profile once the command arrives.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_profile_change_waiting_at_the_other_node_keeps_the_tree() {
    let (mesh, mut first, mut second) = two_nodes().await;
    configure_local(&first, &mut second, configuration()).await;
    let main = second.open("main").await;
    first.node.follows(&second.node).await;
    let [there, here] = [&first, &second].map(|side| side.node.store.member().node);
    let content = mesh.pause_request(here, there);
    let kernel = &first.node.kernel;
    let note = kernel.store_attachment("note.txt".into(), b"note");
    let note = note.await.unwrap();
    let local: ProfileName = "local".parse().unwrap();
    // Accepted together, they go to the holder together, once it has the content of the message.
    let inputs = [
        EventBody::UserMessage {
            text: "read it".into(),
            attachments: vec![note],
            unviewable: vec![],
            earlier: vec![],
            quote: None,
        },
        EventBody::SetProfile {
            profile: local.clone(),
        },
    ]
    .map(|body| Event {
        id: EventId::new(),
        session: main.id,
        source: EventSource::Cli,
        body,
        received_at: Utc::now(),
    });
    let accepted = kernel.accept(&inputs, None).await.unwrap();
    assert_eq!(accepted, [Accepted::New; 2]);
    tokio::time::timeout(PATIENCE, content.reached.notified())
        .await
        .unwrap();
    second.roam(main.id, "first").await;

    let failed = |body: &EntryBody| matches!(body, EntryBody::RoamFailed { .. });
    second.until_logged(main.id, failed).await;
    let unusable = RoamObstacle::NoReplyModel {
        session: main.name.clone(),
        profile: local,
    };
    assert_eq!(
        failures(&second.log(main.id).await),
        [RoamFailure::from(unusable)]
    );
    content.resume.notify_one();
    let asked = tokio::time::timeout(PATIENCE, second.backup.recv()).await;
    let asked = asked.unwrap().unwrap();
    assert!(asked.contains("read it"));
    asked.respond(reply("read"));
    assert!(!first.is_asked());
    stop([second, first]).await;
}

/// A third node that was still taking a commit from the node a tree left, when it brought the same
/// commit and more from the one the tree went to, keeps its copy: it goes on following, and the
/// tree can go there next.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_copy_goes_on_when_two_holders_told_it_of_the_same_commit() {
    let (mesh, mut first, mut second) = two_nodes().await;
    let home = tempfile::tempdir().unwrap();
    space::join(&mesh, &first.node, home.path(), "third").await;
    let (asking, prompts) = provider();
    let mut third = Side::new(space::start(&mesh, home, asking).await, prompts);
    let (main, notes) = (second.open("main").await, second.open("notes").await);
    second.say(main.id, "hello").await;
    second.asked("hello").await.respond(reply("hi"));
    second
        .until(main.id, |state| *state == ActorState::Idle)
        .await;
    // The next thing the third asks of the second is then the content of the commit it is told of.
    let [here, there] = [&third, &second].map(|side| side.node.store.member().node);
    let level = second.node.store.prepare_holder(main.id, here);
    let level = tokio::time::timeout(PATIENCE, level).await.unwrap();
    assert_eq!(level.unwrap(), None);
    let content = mesh.pause_request(here, there);
    let kernel = &second.node.kernel;
    let note = kernel
        .store_attachment("note.txt".into(), b"note")
        .await
        .unwrap();
    let said = kernel.submit(main.id, EventId::new(), "read it".into(), vec![note]);
    assert_eq!(said.await.unwrap(), Accepted::New);
    tokio::time::timeout(PATIENCE, content.reached.notified())
        .await
        .unwrap();
    let asked = second.asked("read it").await;
    asked.respond(calls(vec![go("first")]));
    first.asked("read it").await.respond(reply("read"));
    third.until_logged(main.id, arrived).await;

    // What the second told is taken in order, so its next commit comes after the held one.
    content.resume.notify_one();
    second.say(notes.id, "note this").await;
    let consumed = |body: &EntryBody| body.consumed().is_some();
    third.until_logged(notes.id, consumed).await;
    second.asked("note this").await.respond(reply("noted"));
    first.say(main.id, "go on").await;
    first.asked("go on").await.respond(calls(vec![go("third")]));
    third.asked("go on").await.respond(reply("here"));
    third
        .until(main.id, |state| *state == ActorState::Idle)
        .await;
    for side in [third, second, first] {
        side.node.stop().await;
    }
}

/// A Run counts its Rounds through the nodes it goes on at, and a reply model that failed on one of
/// them is asked again on the next.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_run_keeps_its_count_and_leaves_its_failures_behind() {
    let (_mesh, mut first, mut second) = two_nodes().await;
    let mut document = configuration();
    document["run"] = serde_json::json!({"max_rounds": 2});
    document["endpoint"]["backup"] = document["endpoint"]["reply"].clone();
    document["endpoint"]["backup"]["model"] = "worker".into();
    document["profile"]["default"]["reply"] = serde_json::json!(["reply", "backup"]);
    space::write_configuration(&first.node, &document);
    // Each node tries the new endpoint before it runs with it.
    let tried = async { first.backup.recv().await.unwrap().respond(reply("OK")) };
    tokio::join!(space::apply(&first.node), tried);
    let tried = async { second.backup.recv().await.unwrap().respond(reply("OK")) };
    tokio::join!(space::caught_up(&second.node, &first.node), tried);
    let main = second.open("main").await;
    second.say(main.id, "work on it").await;
    let unreachable = Failure {
        code: code::PROVIDER_BAD_RESPONSE.into(),
        message: "out of reach from here".into(),
        retryable: false,
    };
    second.asked("work on it").await.respond(Err(unreachable));
    let backup = tokio::time::timeout(PATIENCE, second.backup.recv()).await;
    backup.unwrap().unwrap().respond(calls(vec![go("first")]));
    // The first model again, and no other.
    let there = first.asked("work on it").await;
    there.respond(calls(vec![call("schedule_list", "{}")]));
    let ended = |body: &EntryBody| matches!(body, EntryBody::RunEnded { .. });
    let ended = first.until_logged(main.id, ended).await;
    assert!(matches!(
        ended.body,
        EntryBody::RunEnded {
            end: RunEnd::BudgetExhausted,
            ..
        }
    ));
    assert_eq!(runs(&first.log(main.id).await).len(), 1);
    stop([second, first]).await;
}

/// The node a tree went to gives its reminders from then on, also while the one that heard the
/// schedule being made is out of reach.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_reminder_comes_where_the_tree_went() {
    let (mesh, mut first, mut second) = two_nodes().await;
    let main = second.open("main").await;
    first.node.follows(&second.node).await;
    second.say(main.id, "remind me").await;
    let due = Utc::now() + Duration::from_secs(2);
    let schedule = serde_json::json!({"at": due.to_rfc3339(), "message": "it is time"});
    let schedule = call("schedule_create", &schedule.to_string());
    let asked = second.asked("remind me").await;
    asked.respond(calls(vec![schedule]));
    let asked = second.asked("remind me").await;
    asked.respond(calls(vec![go("first")]));
    first.asked("remind me").await.respond(reply("I will"));
    part(&mesh, &first.node, &second.node);
    first.asked("it is time").await.respond(reply("done"));
    first
        .until(main.id, |state| *state == ActorState::Idle)
        .await;
    stop([second, first]).await;
}

/// Going to another node leaves a reply owed: the owner takes the conversation back to an input and
/// sends the tree away at once, and the input is answered where the tree arrives.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_input_gone_back_to_is_answered_where_the_tree_went() {
    let (_mesh, mut first, mut second) = two_nodes().await;
    let main = second.open("main").await;
    first.node.follows(&second.node).await;
    second.say(main.id, "one").await;
    second.asked("one").await.respond(reply("first answer"));
    let replied = |body: &EntryBody| matches!(body, EntryBody::RunEnded { .. });
    second.until_logged(main.id, replied).await;
    let log = second.log(main.id).await;
    let input = log.iter().find(|entry| entry.body.consumed().is_some());
    let there = NodeRef {
        id: first.node.store.member().node,
        name: "first".parse().unwrap(),
    };
    let owner = |body| Event {
        id: EventId::new(),
        session: main.id,
        source: EventSource::Cli,
        body,
        received_at: Utc::now(),
    };
    let back = owner(EventBody::Backtrack {
        to: Some(input.unwrap().pos),
    });
    let away = owner(EventBody::Roam { to: there });
    let accepted = second.node.kernel.accept(&[back, away], None).await;
    assert_eq!(accepted.unwrap(), [Accepted::New, Accepted::New]);
    let asked = first.asked("one").await;
    assert!(!asked.contains("first answer"));
    asked.respond(reply("second answer"));
    first
        .until(main.id, |state| *state == ActorState::Idle)
        .await;
    assert!(!second.is_asked());
    stop([second, first]).await;
}

/// The Agent is offered to go elsewhere once there is somewhere to go, connected or not. That a
/// node joined starts nothing: it hears so when it next works.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_agent_can_go_elsewhere_once_the_space_has_another_node() {
    let mesh = Mesh::default();
    let (asking, prompts) = provider();
    let mut first = Side::new(space::founded(&mesh, asking).await, prompts);
    let main = first.open("main").await;
    let offered = |prompt: &Prompt| {
        let mut tools = prompt.request.tools.iter();
        tools.any(|tool| tool.name == "self_roam")
    };
    first.say(main.id, "one").await;
    let alone = first.asked("one").await;
    assert!(!offered(&alone));
    alone.respond(reply("answer"));
    let home = tempfile::tempdir().unwrap();
    space::join(&mesh, &first.node, home.path(), "second").await;
    first
        .until(main.id, |state| *state == ActorState::Idle)
        .await;
    assert_eq!(runs(&first.log(main.id).await).len(), 1);
    // The second node is not running.
    first.say(main.id, "two").await;
    let accompanied = first.asked("two").await;
    assert!(offered(&accompanied));
    accompanied.respond(calls(vec![send("research", "look into it")]));
    let child = first.asked("look into it").await;
    assert!(!offered(&child), "a child goes where its root goes");
    child.respond(reply("found it"));
    first.asked("two").await.respond(reply("answer"));
    first.node.stop().await;
}
