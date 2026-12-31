//! A command that takes longer than its call waits goes on, and its end reaches the Session that
//! left it running. Every request to a model waits for the test.
#![expect(clippy::unwrap_used, reason = "test helpers fail by panicking")]
use crate::support::{sides::*, *};
use enco_core::*;
use enco_kernel::*;
use serde_json::{Value, json};
use std::{
    fs::File,
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

/// How a command that waits for the test ends once it is let go.
const LAST: &str = "read line < go; echo after; exit 3";

/// A command that has written `before` and waits, as whoever reads the pipe it holds open sees it.
struct Waiting {
    alive: BufReader<File>,
    workspace: PathBuf,
}

impl Waiting {
    /// The arguments of a call that leaves such a command running in `workspace`, where it finds
    /// its pipes; it goes on with `then`.
    fn arguments(workspace: &Path, then: &str) -> Value {
        pipe(&workspace.join("alive"));
        pipe(&workspace.join("go"));
        // The programs it starts hold the pipe as well.
        let command = format!("exec 3> alive; echo up >&3; echo before; {then}");
        json!({ "command": command, "background": true })
    }

    /// Wait until it runs in `workspace`.
    async fn started(workspace: &Path) -> Self {
        let workspace = workspace.to_owned();
        within(move || {
            let mut alive = BufReader::new(File::open(workspace.join("alive")).unwrap());
            assert_eq!(alive.read_line(&mut String::new()).unwrap(), 3);
            Self { alive, workspace }
        })
        .await
    }

    /// Let it go on.
    async fn let_go(&self) {
        let go = self.workspace.join("go");
        within(move || {
            File::options()
                .write(true)
                .open(go)
                .unwrap()
                .write_all(b"\n")
        })
        .await
        .unwrap();
    }

    /// Wait until it is gone with every program it started.
    async fn gone(mut self) {
        within(move || self.alive.read_to_end(&mut Vec::new()).unwrap()).await;
    }
}

/// What the call `left` gave, which left a command running, and what its settlement says of that.
fn goes_on<'a>(log: &'a [Entry], left: &ToolCall) -> (&'a str, BackgroundCommand) {
    let (_, content) = settled(log, left);
    let background = log.iter().find_map(|entry| match &entry.body {
        EntryBody::ToolCallSettled { call, result, .. } if *call == left.id => {
            result.background.clone()
        }
        _ => None,
    });
    (content, background.unwrap())
}

/// How the commands ended that `log` tells of, in order, each with the last part of its output.
fn ends(log: &[Entry]) -> Vec<(BackgroundCommandEnd, &str)> {
    let consumed = log.iter().filter_map(|entry| entry.body.consumed());
    let ended = consumed.filter_map(|event| match &event.body {
        EventBody::BackgroundCommandEnded(ended) => Some((ended.end, ended.output.as_str())),
        _ => None,
    });
    ended.collect()
}

fn tells_an_end(body: &EntryBody) -> bool {
    let event = body.consumed();
    event.is_some_and(|event| matches!(event.body, EventBody::BackgroundCommandEnded(_)))
}

/// The commands that have not ended yet, as the status of `side` lists them.
async fn listed(side: &Side) -> Vec<CallId> {
    let status = side.node.status().await;
    let listed = status.node.background_commands.iter();
    listed.map(|ongoing| ongoing.call).collect()
}

async fn one_node() -> (Mesh, Side) {
    let mesh = Mesh::default();
    let (provider, prompts) = provider();
    let node = space::founded(&mesh, provider).await;
    (mesh, Side::new(node, prompts))
}

/// The call returns while the command goes on, with what the command has written by then. Cancelling
/// the Run that made it changes nothing for the command, and its end starts another.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_command_goes_on_after_its_call_and_its_end_wakes_the_session() {
    let (_mesh, mut side) = one_node().await;
    let main = side.open("main").await;
    let build = call(
        "shell_exec",
        &Waiting::arguments(&workspace(&side), LAST).to_string(),
    );
    side.say(main.id, "build it").await;
    side.asked("build it")
        .await
        .respond(calls(vec![build.clone()]));
    let waiting = Waiting::started(&workspace(&side)).await;
    let asked = side.asked("build it").await;
    let log = side.log(main.id).await;
    let (given, command) = goes_on(&log, &build);
    let (about, output) = given.split_once("\n\n").unwrap();
    assert!(about.contains(&build.id.to_string()), "{about}");
    assert!(about.contains(&command.output_file), "{about}");
    assert_eq!(output, "before\n");
    let file = home_at(side.node.root()).expand(&command.output_file);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "before\n");

    side.node.kernel.cancel(main.id).await.unwrap();
    side.until(main.id, is_idle).await;
    drop(asked);
    waiting.let_go().await;
    side.asked("before\nafter\n").await.respond(reply("built"));
    side.until(main.id, is_idle).await;
    let log = side.log(main.id).await;
    let exited = BackgroundCommandEnd::Exited { code: Some(3) };
    assert_eq!(ends(&log), [(exited, "before\nafter\n")]);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "before\nafter\n");
    waiting.gone().await;
    side.node.stop().await;
}

/// An end that comes while the Round that left the command running still goes on is read after it. One
/// that cannot be written is written once it can be, though nothing else happens to the Session.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_end_waits_for_the_round_and_for_a_store_that_does_not_take_it() {
    let (_mesh, mut side) = one_node().await;
    let main = side.open("main").await;
    let place = workspace(&side);
    let serve = call("shell_exec", &Waiting::arguments(&place, LAST).to_string());
    let stop_it = call("shell_stop", &json!({ "id": serve.id }).to_string());
    pipe(&place.join("built"));
    let wait = call("shell_exec", r#"{"command": "read line < built"}"#);
    side.say(main.id, "try it").await;
    let asked = side.asked("try it").await;
    let database = refuse(&side, "INSERT ON inbox");
    let at_once = [&serve, &stop_it, &wait].map(Clone::clone);
    asked.respond(calls(at_once.into()));
    let waiting = Waiting::started(&place).await;
    waiting.gone().await;
    // The stop is answered once the end was to be written, which the store refused.
    side.until_logged(main.id, settles(&stop_it)).await;
    assert_eq!(
        settled(&side.log(main.id).await, &stop_it).0,
        &Settlement::Ok
    );
    assert!(side.node.store.pending(main.id).await.unwrap().is_empty());
    // It has ended, though the Session is not told yet.
    assert_eq!(listed(&side).await, []);
    let mut inputs = side.node.store.inbox_changes();
    allow(&database);
    let told = tokio::time::timeout(space::PATIENCE, inputs.wait_for(main.id));
    told.await.unwrap();
    within(move || std::fs::write(place.join("built"), "\n").unwrap()).await;
    side.asked("before\n").await.respond(reply("tried"));
    side.until(main.id, is_idle).await;
    let log = side.log(main.id).await;
    let at = |found: &dyn Fn(&EntryBody) -> bool| log.iter().position(|entry| found(&entry.body));
    assert!(at(&settles(&wait)).unwrap() < at(&tells_an_end).unwrap());
    assert_eq!(ends(&log), [(BackgroundCommandEnd::Stopped, "before\n")]);
    side.node.stop().await;
}

/// Output that nothing was written to for more than a week goes when another command is left running,
/// but not that of a command that still runs, however long it has written nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn old_output_goes_when_another_command_is_left_running() {
    let (_mesh, mut side) = one_node().await;
    let main = side.open("main").await;
    pipe(&workspace(&side).join("never"));
    let [silent, another] = std::array::from_fn(|_| {
        let command = json!({ "command": "read line < never", "background": true });
        call("shell_exec", &command.to_string())
    });
    side.say(main.id, "serve it").await;
    side.asked("serve it")
        .await
        .respond(calls(vec![silent.clone()]));
    let asked = side.asked("serve it").await;
    let log = side.log(main.id).await;
    let (_, command) = goes_on(&log, &silent);
    let silent = home_at(side.node.root()).expand(&command.output_file);
    let [old, recent] = ["old.out", "recent.out"].map(|name| silent.with_file_name(name));
    for (path, days) in [(&old, 8), (&recent, 6), (&silent, 8)] {
        let file = File::options().create(true).append(true).open(path);
        let written_at = SystemTime::now() - Duration::from_hours(days * 24);
        file.unwrap().set_modified(written_at).unwrap();
    }
    asked.respond(calls(vec![another]));
    side.asked("serve it").await.respond(reply("it runs"));
    side.until(main.id, is_idle).await;
    let kept = [&old, &recent, &silent].map(|path| path.exists());
    assert_eq!(kept, [false, true, true]);
    side.node.stop().await;
}

/// Enco stops, and its commands with it. The next start says so once, with what the file has.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_command_that_enco_stopped_with_is_told_to_be_cut_off_once() {
    let (mesh, mut side) = one_node().await;
    let main = side.open("main").await;
    let serve = call(
        "shell_exec",
        &Waiting::arguments(&workspace(&side), LAST).to_string(),
    );
    side.say(main.id, "serve it").await;
    side.asked("serve it")
        .await
        .respond(calls(vec![serve.clone()]));
    let waiting = Waiting::started(&workspace(&side)).await;
    side.asked("serve it").await.respond(reply("it runs"));
    side.until(main.id, is_idle).await;

    let mut side = side.restart(&mesh, || {}).await;
    waiting.gone().await;
    side.asked("before\n").await.respond(reply("I will look"));
    side.until(main.id, is_idle).await;
    let mut side = side.restart(&mesh, || {}).await;
    side.say(main.id, "how is it?").await;
    side.asked("how is it?").await.respond(reply("cut off"));
    side.until(main.id, is_idle).await;
    let log = side.log(main.id).await;
    assert_eq!(ends(&log), [(BackgroundCommandEnd::CutOff, "before\n")]);
    side.node.stop().await;
}

/// Only the Session that left a command running stops it, by its ID and where it runs. It goes with
/// every program it started, and its end is told as any other.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_session_stops_its_own_command_where_it_runs() {
    let (_mesh, mut first, second) = two_nodes().await;
    let main = first.open("main").await;
    let place = workspace(&second);
    let serve = there(
        "shell_exec",
        Waiting::arguments(&place, "(read line < go); true"),
    );
    first.say(main.id, "serve it").await;
    let asked = introduced(&mut first, "second", "serve it").await;
    asked.respond(calls(vec![serve.clone()]));
    let waiting = Waiting::started(&place).await;
    // It is held there once the call has settled.
    first.until_logged(main.id, settles(&serve)).await;
    let id = json!({ "id": serve.id });
    // Another Session, another ID, and another node.
    let notes = first.open("notes").await;
    first.say(notes.id, "stop it").await;
    let stranger = there("shell_stop", id.clone());
    let asked = introduced(&mut first, "second", "stop it").await;
    asked.respond(calls(vec![stranger.clone()]));
    first.asked("stop it").await.respond(reply("not mine"));
    first.until(notes.id, is_idle).await;
    let unknown = there("shell_stop", json!({ "id": CallId::new() }));
    let elsewhere = call("shell_stop", &id.to_string());
    let stop_it = there("shell_stop", id);
    let asked = first.asked("serve it").await;
    asked.respond(calls(vec![
        unknown.clone(),
        elsewhere.clone(),
        stop_it.clone(),
    ]));
    waiting.gone().await;
    // The end comes from the other node, and may be here only after the next Round has begun.
    first.asked("serve it").await.respond(reply("stopped"));
    first.until_logged(main.id, tells_an_end).await;

    let log = first.log(main.id).await;
    let notes = first.log(notes.id).await;
    let refused = [(&notes, &stranger), (&log, &unknown), (&log, &elsewhere)];
    for (log, call) in refused {
        let (outcome, content) = settled(log, call);
        assert!(matches!(outcome, Settlement::Failed { .. }), "{content}");
    }
    // It says which does run there.
    assert!(settled(&log, &unknown).1.contains(&serve.id.to_string()));
    assert_eq!(settled(&log, &stop_it).0, &Settlement::Ok);
    assert_eq!(ends(&log), [(BackgroundCommandEnd::Stopped, "before\n")]);
    stop([second, first]).await;
}

/// The Session goes to another node, and the command stays; its end finds the Session.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_end_of_a_command_finds_its_session_at_another_node() {
    let (_mesh, mut first, mut second) = two_nodes().await;
    let main = first.open("main").await;
    let build = call(
        "shell_exec",
        &Waiting::arguments(&workspace(&first), LAST).to_string(),
    );
    first.say(main.id, "build it").await;
    first
        .asked("build it")
        .await
        .respond(calls(vec![build.clone()]));
    let waiting = Waiting::started(&workspace(&first)).await;
    first
        .asked("build it")
        .await
        .respond(calls(vec![go("second")]));
    second.asked("build it").await.respond(reply("I am here"));
    second.until(main.id, is_idle).await;
    waiting.let_go().await;
    second.asked("after").await.respond(reply("built"));
    let log = second.log(main.id).await;
    let exited = BackgroundCommandEnd::Exited { code: Some(3) };
    assert_eq!(ends(&log), [(exited, "before\nafter\n")]);
    stop([first, second]).await;
}

/// A node ran a command for a Session elsewhere and stopped before it had heard that the call
/// settled. It hears of that only after it has started again, and tells that the command was cut
/// off then.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_node_that_hears_of_a_command_after_its_restart_says_it_was_cut_off() {
    let (mesh, mut first, second) = two_nodes().await;
    let main = first.open("main").await;
    let place = workspace(&second);
    let serve = there("shell_exec", Waiting::arguments(&place, LAST));
    first.say(main.id, "serve it").await;
    let asked = introduced(&mut first, "second", "serve it").await;
    let settlement = "INSERT ON log WHEN json_extract(NEW.body,'$.kind')='tool_call_settled'";
    let database = refuse(&second, settlement);
    asked.respond(calls(vec![serve.clone()]));
    let waiting = Waiting::started(&place).await;
    first.asked("serve it").await.respond(reply("it runs"));
    first.until(main.id, is_idle).await;
    let second = second.restart(&mesh, || allow(&database)).await;
    waiting.gone().await;
    first.asked("before\n").await.respond(reply("I will look"));
    let log = first.log(main.id).await;
    assert_eq!(ends(&log), [(BackgroundCommandEnd::CutOff, "before\n")]);
    stop([second, first]).await;
}

/// A halt stops the commands of the subtree too, wherever they run, and nothing wakes the Session.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_halt_stops_a_command_at_another_node_and_wakes_no_one() {
    let (mesh, mut first, second) = two_nodes().await;
    let main = first.open("main").await;
    let place = workspace(&second);
    let serve = there("shell_exec", Waiting::arguments(&place, LAST));
    first.say(main.id, "serve it").await;
    let asked = introduced(&mut first, "second", "serve it").await;
    asked.respond(calls(vec![serve.clone()]));
    let waiting = Waiting::started(&place).await;
    first.asked("serve it").await.respond(reply("it runs"));
    first.until(main.id, is_idle).await;
    space::followed(&second.node, &first.node).await;
    assert_eq!(
        [listed(&first).await, listed(&second).await],
        [[serve.id]; 2]
    );
    first.node.kernel.halt(main.id).await.unwrap();
    waiting.gone().await;
    assert_eq!(listed(&first).await, []);

    // The node says nothing of it after a restart either.
    let second = second.restart(&mesh, || {}).await;
    first.say(main.id, "how is it?").await;
    first.asked("how is it?").await.respond(reply("halted"));
    first.until(main.id, is_idle).await;
    assert_eq!(ends(&first.log(main.id).await), []);
    stop([second, first]).await;
}

/// The first node stopped before it recorded what came of the call, so its Log does not say that a
/// command goes on. A halt stops the command all the same.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_halt_stops_a_command_whose_call_settled_with_no_answer() {
    let (mesh, mut first, second) = two_nodes().await;
    let main = first.open("main").await;
    let place = workspace(&second);
    let serve = there("shell_exec", Waiting::arguments(&place, LAST));
    first.say(main.id, "serve it").await;
    let asked = introduced(&mut first, "second", "serve it").await;
    let settlement = "INSERT ON log WHEN json_extract(NEW.body,'$.kind')='tool_call_settled'";
    let database = refuse(&first, settlement);
    asked.respond(calls(vec![serve.clone()]));
    let waiting = Waiting::started(&place).await;
    let stopped = |state: &ActorState| matches!(state, ActorState::Stopped { .. });
    first.until(main.id, stopped).await;
    let first = first.restart(&mesh, || allow(&database)).await;
    first.until_logged(main.id, settles(&serve)).await;
    let log = first.log(main.id).await;
    let (outcome, content) = settled(&log, &serve);
    assert!(matches!(outcome, Settlement::Unknown { .. }), "{content}");
    // The node it runs on knows of it all the same.
    assert_eq!(listed(&second).await, [serve.id]);
    assert_eq!(listed(&first).await, []);

    first.node.kernel.halt(main.id).await.unwrap();
    waiting.gone().await;
    stop([second, first]).await;
}

/// The owner halts a Session where its command runs, while the node that holds the Session is out of
/// reach. The command stops at once, though the Session takes the halt only later.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_halt_stops_a_command_before_its_session_takes_it() {
    let (mesh, mut first, second) = two_nodes().await;
    let main = first.open("main").await;
    let place = workspace(&second);
    let serve = there("shell_exec", Waiting::arguments(&place, LAST));
    first.say(main.id, "serve it").await;
    let asked = introduced(&mut first, "second", "serve it").await;
    asked.respond(calls(vec![serve.clone()]));
    let waiting = Waiting::started(&place).await;
    first.asked("serve it").await.respond(reply("it runs"));
    first.until(main.id, is_idle).await;
    space::followed(&second.node, &first.node).await;

    space::part(&mesh, &first.node, &second.node);
    second.node.kernel.halt(main.id).await.unwrap();
    waiting.gone().await;
    // The node that holds the Session has not heard of that, and says why.
    let page = first.node.status().await.document(None);
    let log = first.log(main.id).await;
    let (_, command) = goes_on(&log, &serve);
    let line = format!(
        "\nCommands in the background:\n- `{}` · Session `main` · since {} · on `second`, not connected · id `{}` · output in `{}`\n",
        command.line,
        command.started_at.format("%Y-%m-%d %H:%M, %A"),
        serve.id,
        command.output_file,
    );
    assert!(page.contains(&line), "{page}");
    space::mend(&mesh, &first.node, &second.node);
    stop([second, first]).await;
}

/// The owner archives a Session while the node that holds it is out of reach, so the halt that the
/// archive brings is not written yet. The command it left running here stops all the same, and the
/// one that runs there is not listed here any more.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_archive_stops_a_command_while_the_node_that_holds_the_session_is_out_of_reach() {
    let (mesh, first, mut second) = two_nodes().await;
    let main = second.open("main").await;
    let [here, there] = [workspace(&first), workspace(&second)];
    let mut runs_here = Waiting::arguments(&here, LAST);
    runs_here["node"] = json!("first");
    let left = [runs_here, Waiting::arguments(&there, LAST)]
        .map(|arguments| call("shell_exec", &arguments.to_string()));
    second.say(main.id, "serve them").await;
    let asked = introduced(&mut second, "first", "serve them").await;
    asked.respond(calls(left.to_vec()));
    let here = Waiting::started(&here).await;
    let there = Waiting::started(&there).await;
    second.asked("serve them").await.respond(reply("they run"));
    second.until(main.id, is_idle).await;
    space::followed(&first.node, &second.node).await;
    let left = left.map(|call| call.id);
    assert_eq!(listed(&first).await, left);

    space::part(&mesh, &first.node, &second.node);
    first.node.kernel.archive("main").await.unwrap();
    assert!(!listed(&first).await.contains(&left[1]));
    here.gone().await;
    space::mend(&mesh, &first.node, &second.node);
    there.gone().await;
    stop([second, first]).await;
}
