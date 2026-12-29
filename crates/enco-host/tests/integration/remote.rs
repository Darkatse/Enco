//! A Session has another node run its calls while it stays where it is. Two nodes over a mesh, with
//! a kernel each; the Session is on the first, and every request to a model waits for the test.
#![expect(clippy::unwrap_used, reason = "test helpers fail by panicking")]
use crate::support::{
    sides::*,
    space::{self, PATIENCE, part},
    *,
};
use enco_core::*;
use enco_host::status::Asked;
use enco_kernel::*;
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    fs::File,
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    sync::Arc,
};
use tokio_util::sync::CancellationToken;

const PNG: &[u8] = include_bytes!("../../../enco-kernel/src/image/probe.png");

/// A call of `tool` with `arguments` that names the node `second`.
fn there(tool: &str, mut arguments: Value) -> ToolCall {
    arguments["node"] = "second".into();
    call(tool, &arguments.to_string())
}

fn workspace(side: &Side) -> PathBuf {
    side.node.root().join("workspace")
}

/// How `log` settles `call`: the outcome with the text the model reads.
fn settled<'a>(log: &'a [Entry], call: &ToolCall) -> (&'a Settlement, &'a str) {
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

/// Who runs `call`, as `log` has it; none when it did not start.
fn executor<'a>(log: &'a [Entry], call: &ToolCall) -> Option<&'a Executor> {
    log.iter().find_map(|entry| match &entry.body {
        EntryBody::ToolCallStarted {
            call: started,
            executor,
            ..
        } if *started == call.id => Some(executor),
        _ => None,
    })
}

fn settles(call: &ToolCall) -> impl Fn(&EntryBody) -> bool {
    let id = call.id;
    move |body| matches!(body, EntryBody::ToolCallSettled { call, .. } if *call == id)
}

/// Have the next request of `side` with `text` answered by a call that names `node`, which
/// introduces itself instead of running it; the request after that, whose calls run there.
async fn introduced(side: &mut Side, node: &str, text: &str) -> Prompt {
    let look = call("fs_list", &json!({"path": ".", "node": node}).to_string());
    side.asked(text).await.respond(calls(vec![look]));
    side.asked(text).await
}

/// A named pipe at `path`, which a call can hold open.
fn pipe(path: &Path) {
    let made = std::process::Command::new("mkfifo").arg(path).status();
    assert!(made.unwrap().success());
}

/// Do `blocking` on a thread of its own, within the time a test gives anything.
async fn within<T: Send + 'static>(blocking: impl FnOnce() -> T + Send + 'static) -> T {
    let done = tokio::task::spawn_blocking(blocking);
    tokio::time::timeout(PATIENCE, done).await.unwrap().unwrap()
}

/// A command that goes on until it is killed, as whoever reads the pipe it holds open sees it.
struct Command(BufReader<File>);

impl Command {
    /// A call that runs such a command on the second node, whose pipes are in `workspace` there.
    fn call(workspace: &Path) -> ToolCall {
        pipe(&workspace.join("alive"));
        pipe(&workspace.join("never"));
        // What waits is a process that the shell starts, as most of a command's work is.
        let command = "(echo up; read line < never) > alive; true";
        there("shell_exec", json!({ "command": command }))
    }

    /// Wait until it runs.
    async fn started(workspace: &Path) -> Self {
        let alive = workspace.join("alive");
        within(move || {
            let mut alive = BufReader::new(File::open(alive).unwrap());
            assert_eq!(alive.read_line(&mut String::new()).unwrap(), 3);
            Self(alive)
        })
        .await
    }

    /// Wait until it was killed.
    async fn ended(mut self) {
        within(move || self.0.read_to_end(&mut Vec::new()).unwrap()).await;
    }
}

/// The nodes that `log` introduces, in order.
fn introductions(log: &[Entry]) -> Vec<&NodeRef> {
    let introduced = log.iter().filter_map(|entry| entry.body.introduced());
    introduced.collect()
}

/// Assert that `log` has `call` settled as one that ran nowhere.
fn not_executed(log: &[Entry], call: &ToolCall) {
    let (outcome, content) = settled(log, call);
    assert!(matches!(outcome, Settlement::Failed { .. }), "{content}");
    assert!(content.contains("not executed: "), "{content}");
    assert_eq!(executor(log, call), None);
}

/// No call runs on a node that the model has not been told of. The node introduces itself instead,
/// once for all calls of the reply, as it is registered; made again, the calls run.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_node_introduces_itself_before_it_runs_a_call() {
    let (_mesh, mut first, second) = two_nodes().await;
    let readme = second.node.root().join("node/README.md");
    std::fs::create_dir_all(readme.parent().unwrap()).unwrap();
    std::fs::write(&readme, "The registered README").unwrap();
    space::apply(&second.node).await;
    std::fs::write(&readme, "A draft").unwrap();
    let main = first.open("main").await;
    first.say(main.id, "write it").await;
    let made = || {
        let write = json!({"path": "made.txt", "content": "made"});
        [
            there("fs_write", write),
            there("fs_read", json!({"path": "made.txt"})),
        ]
    };
    let unheard = made();
    let asked = first.asked("write it").await;
    asked.respond(calls(unheard.to_vec()));
    let asked = first.asked("write it").await;
    assert!(!workspace(&second).join("made.txt").exists());
    assert!(asked.contains("The registered README") && !asked.contains("A draft"));
    let log = first.log(main.id).await;
    for call in &unheard {
        not_executed(&log, call);
    }
    // The results follow their reply with nothing in between.
    let bodies = log.iter().map(|entry| &entry.body);
    let from_the_results = bodies.skip_while(|body| !settles(&unheard[0])(body));
    assert!(matches!(
        from_the_results.take(4).collect::<Vec<_>>()[..],
        [
            EntryBody::ToolCallSettled { .. },
            EntryBody::ToolCallSettled { .. },
            EntryBody::NodeIntroduced { .. },
            EntryBody::RoundEnded { .. },
        ]
    ));

    let heard = made();
    asked.respond(calls(heard.to_vec()));
    first.asked("write it").await.respond(reply("done"));
    let log = first.log(main.id).await;
    for call in &heard {
        assert_eq!(settled(&log, call).0, &Settlement::Ok);
    }
    assert_eq!(introductions(&log), [&second.node.store.node()]);
    stop([second, first]).await;
}

/// Whether the model was told of a node is read from the request that its reply answers. Once a
/// summary stands for the introduction, the node introduces itself again.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_node_introduces_itself_again_once_the_request_no_longer_does() {
    let mesh = Mesh::default();
    let (asking, prompts) = provider();
    let runtime = factory_runtime(fixture(asking, ScriptedProvider::new(vec![])));
    // It summarizes all but the latest Round once there are two results.
    runtime.insert(COMPOSER_BYTES, composer_loaded(Arc::new(HistoryComposer)));
    let mut first = Side::new(space::founded_with(&mesh, runtime).await, prompts);
    let home = tempfile::tempdir().unwrap();
    space::join(&mesh, &first.node, home.path(), "second").await;
    let (idle, unasked) = provider();
    let second = Side::new(space::start(&mesh, home, idle).await, unasked);

    let main = first.open("main").await;
    first.say(main.id, "look there").await;
    let [heard, unheard] = [(); 2].map(|()| there("fs_list", json!({"path": "."})));
    let asked = introduced(&mut first, "second", "look there").await;
    asked.respond(calls(vec![heard.clone()]));
    let summarized = "Summarize the scripted history";
    first.asked(summarized).await.respond(reply("looked"));
    let asked = first.asked("looked").await;
    asked.respond(calls(vec![unheard.clone()]));
    let _next = first.asked(summarized).await;

    let log = first.log(main.id).await;
    assert_eq!(settled(&log, &heard).0, &Settlement::Ok);
    not_executed(&log, &unheard);
    let node = second.node.store.node();
    assert_eq!(introductions(&log), [&node, &node]);
    stop([second, first]).await;
}

/// The model was told of a machine, not of a name: another node that has taken the name of a
/// removed one introduces itself.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_node_that_took_the_name_of_another_introduces_itself() {
    let (mesh, mut first, second) = two_nodes().await;
    let main = first.open("main").await;
    first.say(main.id, "look there").await;
    let asked = introduced(&mut first, "second", "look there").await;
    asked.respond(reply("done"));
    let idle = |state: &ActorState| *state == ActorState::Idle;
    first.until(main.id, idle).await;
    let before = second.node.store.node();
    let removed = first.node.membership.remove(&before.name).await;
    removed.unwrap();
    second.node.stop().await;
    let home = tempfile::tempdir().unwrap();
    space::join(&mesh, &first.node, home.path(), "second").await;
    let (answering, prompts) = provider();
    let namesake = Side::new(space::start(&mesh, home, answering).await, prompts);

    first.say(main.id, "look again").await;
    let look = there("fs_list", json!({"path": "."}));
    let asked = first.asked("look again").await;
    asked.respond(calls(vec![look.clone()]));
    first.asked("look again").await.respond(reply("done"));
    let log = first.log(main.id).await;
    not_executed(&log, &look);
    let now = namesake.node.store.node();
    assert_eq!(introductions(&log), [&before, &now]);
    stop([namesake, first]).await;
}

/// A node that is not connected, or whose host answers no question now, introduces nothing, and
/// what names it certainly did not run.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_node_that_cannot_introduce_itself_runs_nothing() {
    let (mesh, mut first, second) = two_nodes().await;
    let main = first.open("main").await;
    let [silent, apart] = [(); 2].map(|()| there("shell_exec", json!({"command": "touch ran"})));
    first.say(main.id, "run it").await;
    let asked = first.asked("run it").await;
    second.node.answering.shutdown().await.unwrap();
    asked.respond(calls(vec![silent.clone()]));
    let asked = first.asked("run it").await;
    part(&mesh, &first.node, &second.node);
    asked.respond(calls(vec![apart.clone()]));
    first.asked("run it").await.respond(reply("done"));
    let log = first.log(main.id).await;
    for (call, says) in [
        (&silent, "`second` gave no answer"),
        (&apart, "`first` is not connected with `second`"),
    ] {
        not_executed(&log, call);
        let (_, content) = settled(&log, call);
        assert!(content.contains(says), "{content}");
    }
    assert_eq!(introductions(&log), Vec::<&NodeRef>::new());
    assert!(!workspace(&second).join("ran").exists());
    stop([second, first]).await;
}

/// Calls that name a node work with that node alone: its working directory, its home and the
/// variables it registers. What one registers there is the node's own, made by the Session.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn calls_that_name_a_node_work_with_that_node_alone() {
    let (_mesh, mut first, second) = two_nodes().await;
    let main = first.open("main").await;
    first.say(main.id, "work there").await;
    let write = json!({
        "path": "$ENCO_HOME/node/config.toml",
        "content": "[env]\nONLY_THERE = \"yes\"\n",
    });
    let write = there("fs_write", write);
    let register = there("self_apply", json!({"reason": "set a variable"}));
    let asked = introduced(&mut first, "second", "work there").await;
    asked.respond(calls(vec![write.clone(), register.clone()]));
    let command = r#"echo "$ONLY_THERE $ENCO_HOME" | tee here.txt"#;
    let look = there("shell_exec", json!({ "command": command }));
    let read = there("fs_read", json!({"path": "here.txt"}));
    let asked = first.asked("work there").await;
    asked.respond(calls(vec![look.clone(), read.clone()]));
    first.asked("work there").await.respond(reply("done"));
    first
        .until(main.id, |state| *state == ActorState::Idle)
        .await;

    let log = first.log(main.id).await;
    let remote = Executor::Remote {
        node: second.node.store.node(),
    };
    for call in [&write, &register, &look, &read] {
        assert_eq!(settled(&log, call).0, &Settlement::Ok);
        assert_eq!(executor(&log, call), Some(&remote));
    }
    let seen = format!("yes {}", second.node.root().display());
    assert!(settled(&log, &look).1.contains(&seen));
    assert!(settled(&log, &read).1.contains(&seen));
    assert!(workspace(&second).join("here.txt").exists());
    assert!(!workspace(&first).join("here.txt").exists());
    let made = |side: &Side| {
        let registry = side.node.kernel.registry().clone();
        async move { registry.node_registration_by(register.id).await }
    };
    let registered = made(&second).await.unwrap();
    assert_eq!(registered.registration.node.as_str(), "second");
    stop([second, first]).await;
}

/// The calls that `text` suggests of `tool`, each with its arguments as written there.
fn suggested(text: &str, tool: &str) -> Vec<ToolCall> {
    let written = text.split('`');
    let arguments = written.filter_map(|code| code.strip_prefix(tool)?.strip_prefix(' '));
    arguments.map(|arguments| call(tool, arguments)).collect()
}

/// Both nodes hold unregistered changes to the same file. The second refuses to overwrite its own
/// and suggests the call that does. Made on the first just as it is written, that call leaves the
/// file there alone.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_call_that_a_node_suggests_runs_on_that_node() {
    let (_mesh, mut first, second) = two_nodes().await;
    let instructions = |side: &Side| side.node.root().join("AGENTS.md");
    std::fs::write(instructions(&first), "registered").unwrap();
    let registered = space::apply(&first.node).await;
    let registration = registered.registered().unwrap().registration.id;
    space::home_followed(&second.node, &first.node).await;
    for side in [&first, &second] {
        std::fs::write(instructions(side), "changed").unwrap();
    }
    let main = first.open("main").await;
    first.say(main.id, "rewind it").await;
    let rewind = json!({"registration": registration, "paths": ["AGENTS.md"]});
    let rewind = there("self_rewind", rewind);
    let asked = introduced(&mut first, "second", "rewind it").await;
    asked.respond(calls(vec![rewind.clone()]));
    let asked = first.asked("rewind it").await;
    let log = first.log(main.id).await;
    let (outcome, refused) = settled(&log, &rewind);
    assert!(matches!(outcome, Settlement::Failed { .. }), "{refused}");
    assert!(refused.contains("Next, on `second`: "), "{refused}");
    let rewinds = suggested(refused, "self_rewind").into_iter();
    let mut overwrites = rewinds.filter(|rewind| rewind.arguments.contains("overwrite"));
    let overwrite = overwrites.next().unwrap();
    asked.respond(calls(vec![overwrite.clone()]));
    first.asked("rewind it").await.respond(reply("done"));

    let log = first.log(main.id).await;
    let (outcome, rewound) = settled(&log, &overwrite);
    assert_eq!(outcome, &Settlement::Ok, "{rewound}");
    let held = |side: &Side| std::fs::read_to_string(instructions(side)).unwrap();
    assert_eq!([&first, &second].map(held), ["changed", "registered"]);
    // It is reviewed and registered there as well.
    let [review] = &suggested(rewound, "self_history")[..] else {
        panic!("one review is suggested: {rewound}");
    };
    assert!(review.arguments.contains(r#""node":"second""#), "{rewound}");
    stop([second, first]).await;
}

/// Exactly the tools that use the machine take a node, where the Session is told of others: for a
/// child as for its root, though only the root can go there. In a Space of one node, in safe mode
/// and without the owner's context no call can name one.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn calls_can_name_a_node_where_the_session_is_told_of_others() {
    let names_node = |prompt: &Prompt| -> BTreeSet<String> {
        let tools = prompt.request.tools.iter();
        let naming = tools.filter(|tool| !tool.input_schema["properties"]["node"].is_null());
        naming.map(|tool| tool.name.clone()).collect()
    };
    let using_the_machine = [
        "fs_edit",
        "fs_list",
        "fs_read",
        "fs_write",
        "message_send",
        "plugin_rename",
        "plugin_scaffold",
        "self_apply",
        "self_history",
        "self_rewind",
        "self_status",
        "shell_exec",
    ];
    let of_a_child = BTreeSet::from(using_the_machine.map(String::from));
    let mut of_a_root = of_a_child.clone();
    of_a_root.insert("self_roam".into());

    let mesh = Mesh::default();
    let (asking, prompts) = provider();
    let mut first = Side::new(space::founded(&mesh, asking).await, prompts);
    let mut document = configuration();
    document["profile"]["stranger"] = json!({
        "reply": ["reply"], "compaction": ["compaction"], "owner_context": false,
    });
    space::write_configuration(&first.node, &document);
    space::apply(&first.node).await;
    let main = first.open("main").await;
    first.say(main.id, "one").await;
    let alone = first.asked("one").await;
    assert_eq!(names_node(&alone), BTreeSet::new());
    alone.respond(reply("answer"));
    let home = tempfile::tempdir().unwrap();
    space::join(&mesh, &first.node, home.path(), "second").await;

    first.say(main.id, "two").await;
    let root = first.asked("two").await;
    assert_eq!(names_node(&root), of_a_root);
    let stranger = json!({"to": "stranger", "text": "a stranger", "profile": "stranger"});
    let stranger = call("session_send", &stranger.to_string());
    root.respond(calls(vec![send("research", "a child"), stranger]));
    let child = first.asked("a child").await;
    assert_eq!(names_node(&child), of_a_child);
    child.respond(reply("found it"));
    let stranger = first.asked("a stranger").await;
    assert_eq!(names_node(&stranger), BTreeSet::new());
    stranger.respond(reply("found it"));

    first.node.kernel.set_safe_mode(true).await.unwrap();
    let repair = first.open("repair").await;
    first.say(repair.id, "three").await;
    let repairing = first.asked("three").await;
    assert_eq!(names_node(&repairing), BTreeSet::new());
    repairing.respond(reply("answer"));
    first.node.stop().await;
}

/// An image that a call reads on another node and a file it sends from there settle as those of a
/// call here do: this node holds them, though the file is longer than a message between nodes.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_image_and_a_long_file_come_back_whole() {
    let (_mesh, mut first, second) = two_nodes().await;
    let main = first.open("main").await;
    let long: Vec<u8> = (0..17 * 1024 * 1024_u32).map(|at| at as u8).collect();
    std::fs::write(workspace(&second).join("picture.png"), PNG).unwrap();
    std::fs::write(workspace(&second).join("report.bin"), &long).unwrap();
    first.say(main.id, "fetch them").await;
    let look = there("fs_read", json!({"path": "picture.png"}));
    let send = there("message_send", json!({"file": "report.bin"}));
    let asked = introduced(&mut first, "second", "fetch them").await;
    asked.respond(calls(vec![look.clone(), send.clone()]));
    first.asked("fetch them").await.respond(reply("done"));

    let log = first.log(main.id).await;
    let named = |call: &ToolCall| {
        let entry = log.iter().find(|entry| settles(call)(&entry.body));
        entry.unwrap().body.blobs()
    };
    for (call, bytes) in [(&look, PNG), (&send, &long)] {
        let [content] = named(call)[..] else {
            panic!("a call names one thing: {:?}", named(call))
        };
        let held = first.node.store.held_blob(&content).await.unwrap();
        assert!(held.is_some_and(|held| held == bytes));
    }
    stop([second, first]).await;
}

/// A line that is longer than a message between nodes reads the same from another node as here: its
/// beginning, and where the whole is, which this node holds.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_long_result_reads_the_same_from_another_node() {
    let (_mesh, mut first, second) = two_nodes().await;
    let main = first.open("main").await;
    let line = "0123456789abcdef".repeat(17 * 1024 * 1024 / 16);
    for side in [&first, &second] {
        std::fs::write(workspace(side).join("line.json"), &line).unwrap();
    }
    let path = json!({"path": "line.json"});
    let [here, there] = [call("fs_read", &path.to_string()), there("fs_read", path)];
    first.say(main.id, "read it").await;
    let asked = introduced(&mut first, "second", "read it").await;
    asked.respond(calls(vec![here.clone()]));
    let asked = first.asked("read it").await;
    let log = first.log(main.id).await;
    let whole = log.iter().flat_map(|entry| entry.body.blobs());
    let [whole] = whole.collect::<Vec<_>>()[..] else {
        panic!("the whole text is stored")
    };
    // So only the other node can give it.
    std::fs::remove_file(first.node.store.blob_path(&whole)).unwrap();
    asked.respond(calls(vec![there.clone()]));
    first.asked("read it").await.respond(reply("done"));

    let log = first.log(main.id).await;
    assert_eq!(settled(&log, &there), settled(&log, &here));
    let held = first.node.store.held_blob(&whole).await.unwrap().unwrap();
    assert!(held.ends_with(line.as_bytes()));
    stop([second, first]).await;
}

/// A call to a node that the Space does not have, that takes no calls now or that is not connected
/// certainly did not run. Only one that names no node of the Space never starts.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_call_that_another_node_did_not_take_failed_without_running() {
    let (mesh, mut first, second) = two_nodes().await;
    let main = first.open("main").await;
    let touch = json!({"command": "touch ran"});
    let unknown = json!({"command": "touch ran", "node": "third"});
    let unknown = call("shell_exec", &unknown.to_string());
    let [not_serving, apart] = [touch.clone(), touch].map(|touch| there("shell_exec", touch));
    first.say(main.id, "run it").await;
    let asked = introduced(&mut first, "second", "run it").await;
    second.node.answering.shutdown().await.unwrap();
    asked.respond(calls(vec![unknown.clone(), not_serving.clone()]));
    let asked = first.asked("run it").await;
    part(&mesh, &first.node, &second.node);
    asked.respond(calls(vec![apart.clone()]));
    first.asked("run it").await.respond(reply("done"));
    first
        .until(main.id, |state| *state == ActorState::Idle)
        .await;

    let log = first.log(main.id).await;
    for (call, starts, says) in [
        (&unknown, false, "no node named `third`"),
        (&not_serving, true, "not executed: Enco on `second`"),
        (&apart, true, "`first` is not connected with `second`"),
    ] {
        let (outcome, content) = settled(&log, call);
        assert!(matches!(outcome, Settlement::Failed { .. }), "{content}");
        assert!(content.contains(says), "{content}");
        assert_eq!(executor(&log, call).is_some(), starts);
    }
    assert!(!workspace(&second).join("ran").exists());
    stop([second, first]).await;
}

/// The two nodes part while the second runs a call. A command may have done anything, so its outcome
/// is unknown; reading changes nothing, so it can be done again. The node that ran the command stops
/// it, and while it ran it answered other questions.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_call_whose_node_is_lost_may_have_run() {
    let (mesh, mut first, second) = two_nodes().await;
    let main = first.open("main").await;
    let place = workspace(&second);
    let run = Command::call(&place);
    first.say(main.id, "run it").await;
    let asked = introduced(&mut first, "second", "run it").await;
    asked.respond(calls(vec![run.clone()]));
    let running = Command::started(&place).await;
    let page = first.node.status().await;
    let report = page.node.member.reports.get(&second.node.store.node().id);
    assert!(matches!(report, Some(Asked::Reported(_))));
    part(&mesh, &first.node, &second.node);
    running.ended().await;
    let asked = first.asked("run it").await;
    space::mend(&mesh, &first.node, &second.node);

    pipe(&place.join("slow.txt"));
    let read = there("fs_read", json!({"path": "slow.txt"}));
    asked.respond(calls(vec![read.clone()]));
    let slow = place.join("slow.txt");
    // It opens once the call reads the pipe.
    let writing = within(move || File::options().write(true).open(slow).unwrap()).await;
    part(&mesh, &first.node, &second.node);
    first.asked("run it").await.respond(reply("done"));
    drop(writing);

    let log = first.log(main.id).await;
    let (outcome, content) = settled(&log, &run);
    assert!(matches!(outcome, Settlement::Unknown { .. }), "{content}");
    assert!(
        content.contains("no answer came from `second`"),
        "{content}"
    );
    let (outcome, content) = settled(&log, &read);
    assert!(
        matches!(outcome, Settlement::Failed { failure } if failure.retryable),
        "{content}"
    );
    stop([second, first]).await;
}

/// Once the owner cancels the Run, the node that runs its call stops it; what the call had done by
/// then is not known.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_cancelled_call_is_stopped_where_it_runs() {
    let (_mesh, mut first, second) = two_nodes().await;
    let main = first.open("main").await;
    let place = workspace(&second);
    let run = Command::call(&place);
    first.say(main.id, "run it").await;
    let asked = introduced(&mut first, "second", "run it").await;
    asked.respond(calls(vec![run.clone()]));
    let running = Command::started(&place).await;
    assert_eq!(
        first.node.kernel.cancel(main.id).await.unwrap(),
        Cancellation::Requested
    );
    running.ended().await;
    first.until_logged(main.id, settles(&run)).await;
    let log = first.log(main.id).await;
    let (outcome, content) = settled(&log, &run);
    assert!(
        matches!(outcome, Settlement::Unknown { failure } if failure.code == code::CANCELLED),
        "{content}"
    );
    stop([second, first]).await;
}

/// A call that was given up before the node came to run it does not begin there, though the tool
/// itself would not have stopped for that.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_call_given_up_before_it_began_does_not_begin() {
    let (_mesh, first, second) = two_nodes().await;
    let main = first.open("main").await;
    let arguments = json!({"path": "written.txt", "content": "written"});
    let call = RemoteCall {
        root: main.id,
        hold: main.binding.epoch,
        session: main.reference(),
        call: CallId::new(),
        tool: "fs_write".into(),
        arguments: arguments.as_object().unwrap().clone(),
    };
    let given_up = CancellationToken::new();
    given_up.cancel();
    let answered = second.node.kernel.serve_call(call.clone(), given_up);
    assert_eq!(answered.await.unwrap(), Err(Refusal::NotServing));
    assert!(!workspace(&second).join("written.txt").exists());

    let wanted = CancellationToken::new();
    let answered = second.node.kernel.serve_call(call, wanted).await.unwrap();
    assert_eq!(answered.unwrap().outcome, Settlement::Ok);
    assert!(workspace(&second).join("written.txt").exists());
    stop([second, first]).await;
}

/// A node that shuts down stops the calls it runs for others first, and says what came of each.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_node_that_shuts_down_ends_the_calls_of_others() {
    let (_mesh, mut first, second) = two_nodes().await;
    let main = first.open("main").await;
    let place = workspace(&second);
    let run = Command::call(&place);
    first.say(main.id, "run it").await;
    let asked = introduced(&mut first, "second", "run it").await;
    asked.respond(calls(vec![run.clone()]));
    let running = Command::started(&place).await;
    let _home = second.node.stop().await;
    running.ended().await;
    first.asked("run it").await.respond(reply("done"));
    let log = first.log(main.id).await;
    let (outcome, content) = settled(&log, &run);
    assert!(
        matches!(outcome, Settlement::Unknown { failure } if failure.code == code::CANCELLED),
        "{content}"
    );
    first.node.stop().await;
}

/// A tree was taken over, and the node it was taken from does not know. The node that took it over
/// does, and runs nothing for that hold of it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_node_runs_nothing_for_a_hold_it_knows_has_ended() {
    let (mesh, first, mut second) = two_nodes().await;
    let main = second.open("main").await;
    first.node.follows(&second.node).await;
    second.say(main.id, "work on it").await;
    let asked = introduced(&mut second, "first", "work on it").await;
    part(&mesh, &first.node, &second.node);
    first.take_over("main").await;
    // The second node reaches the first again, which has yet to tell it anything.
    let [here, there] = [&first, &second].map(|side| side.node.store.node().id);
    mesh.mend(there, here);
    let run = json!({"command": "touch ran", "node": "first"});
    let run = call("shell_exec", &run.to_string());
    asked.respond(calls(vec![run.clone()]));
    second.until_logged(main.id, settles(&run)).await;
    let log = second.log(main.id).await;
    let (outcome, content) = settled(&log, &run);
    assert!(matches!(outcome, Settlement::Failed { .. }), "{content}");
    assert!(content.contains("not executed"), "{content}");
    assert!(!workspace(&first).join("ran").exists());
    stop([second, first]).await;
}

/// Enco stops before it records what a call came to that another node ran. After the restart nothing
/// here tells of it, so what the call did is not known.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_call_another_node_ran_is_unknown_after_a_restart() {
    let (mesh, mut first, second) = two_nodes().await;
    let main = first.open("main").await;
    let run = there("shell_exec", json!({"command": "touch ran"}));
    first.say(main.id, "run it").await;
    let asked = introduced(&mut first, "second", "run it").await;
    let settles_call = "INSERT ON log WHEN json_extract(NEW.body,'$.kind')='tool_call_settled'";
    let database = refuse(&first, settles_call);
    asked.respond(calls(vec![run.clone()]));
    let stopped = |state: &ActorState| matches!(state, ActorState::Stopped { .. });
    first.until(main.id, stopped).await;
    assert!(workspace(&second).join("ran").exists());

    let first = first.restart(&mesh, || allow(&database)).await;
    first.until_logged(main.id, settles(&run)).await;
    let log = first.log(main.id).await;
    let (outcome, content) = settled(&log, &run);
    assert!(matches!(outcome, Settlement::Unknown { .. }), "{content}");
    assert!(
        content.contains("no answer came from `second`"),
        "{content}"
    );
    stop([second, first]).await;
}
