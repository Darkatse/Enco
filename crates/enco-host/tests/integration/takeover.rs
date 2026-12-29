//! The owner takes a tree over from a node that is out of reach: it goes on from what had arrived,
//! and hears of the rest once that node is back. Nodes over a mesh, with a kernel each.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "test helpers fail by panicking"
)]
use crate::support::{
    sides::*,
    space,
    space::{PATIENCE, followed, mend, part},
    *,
};
use async_trait::async_trait;
use enco_core::*;
use enco_kernel::*;
use serde_json::{Map, Value, json};
use std::{future::Future, sync::Arc, time::Duration};

fn shell(command: &str) -> ToolCall {
    let arguments = serde_json::json!({ "command": command });
    call("shell_exec", &arguments.to_string())
}

fn is_idle(state: &ActorState) -> bool {
    *state == ActorState::Idle
}

fn node_of(side: &Side) -> NodeRef {
    side.node.store.node()
}

/// How a Log says that its Session was taken over.
struct TakenOver<'a> {
    /// The entries before the one that says so.
    before: &'a [Entry],
    /// The node the Log was last written on.
    from: &'a NodeRef,
    /// The node that held the tree.
    holder: &'a NodeRef,
    /// Whether that one was removed from the Space.
    removed: bool,
}

/// Where the one tree there is for `side` to take over, which `holder` has, would go on from, as the
/// owner reads it before they name it.
async fn listed(side: &Side, holder: &Side) -> Option<DateTime<Utc>> {
    let holders = side.node.kernel.takeover_candidates().await.unwrap();
    let [there] = &holders[..] else {
        panic!("{holders:?}");
    };
    assert_eq!(there.holder.name, node_of(holder).name);
    assert!(!there.holder.removed);
    let [candidate] = &there.roots[..] else {
        panic!("{holders:?}");
    };
    candidate.until
}

/// What `log` says of the one takeover it records.
fn takeover(log: &[Entry]) -> TakenOver<'_> {
    let found = log.iter().enumerate().filter_map(|(at, entry)| {
        let EntryBody::HolderChanged { from, cause, .. } = &entry.body else {
            return None;
        };
        let ArrivalCause::Takeover {
            holder, removed, ..
        } = cause
        else {
            return None;
        };
        Some(TakenOver {
            before: &log[..at],
            from,
            holder,
            removed: *removed,
        })
    });
    let mut found: Vec<_> = found.collect();
    assert_eq!(found.len(), 1);
    found.remove(0)
}

/// The inputs `log` records that tell what a former holder had done.
fn notices(log: &[Entry]) -> Vec<(&Event, &ForkNotice)> {
    let consumed = log.iter().filter_map(|entry| entry.body.consumed());
    consumed
        .filter_map(|event| match &event.body {
            EventBody::Fork(notice) => Some((event, notice)),
            _ => None,
        })
        .collect()
}

/// Why it is not known what came of the first such call in `log`.
fn unknown(log: &[Entry]) -> &str {
    let mut settled = log.iter().filter_map(|entry| match &entry.body {
        EntryBody::ToolCallSettled {
            result:
                StoredOutcome {
                    outcome: Settlement::Unknown { failure },
                    ..
                },
            ..
        } => Some(failure.message.as_str()),
        _ => None,
    });
    settled.next().unwrap()
}

/// Wait until `reached` holds of where the tree of `root` is, as `side` sees it.
async fn until_elsewhere(side: &Side, root: SessionId, reached: impl Fn(&Elsewhere) -> bool) {
    let waiting = async {
        loop {
            let there = side.node.store.elsewhere(root).await.unwrap();
            if there.as_ref().is_some_and(&reached) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::time::timeout(PATIENCE, waiting).await.unwrap();
}

/// What the owner said before the nodes were parted has `side` create a child, which answers, and
/// the owner then changes the working directory of `main` there.
async fn goes_on_alone(side: &mut Side, main: SessionId) {
    let asked = side.asked("update the README").await;
    asked.respond(calls(vec![send("docs", "write it there")]));
    let deployed = side.asked("update the README").await;
    deployed.respond(reply("Deployed."));
    let written = side.asked("write it there").await;
    written.respond(reply("written"));
    side.asked("written").await.respond(reply("All done."));
    side.until(main, is_idle).await;
    let elsewhere = side.node.root().join("elsewhere");
    let kernel = &side.node.kernel;
    kernel.set_working_dir(main, elsewhere).await.unwrap();
    let moved = |body: &EntryBody| {
        let event = body.consumed();
        event.is_some_and(|event| matches!(event.body, EventBody::SetWorkingDir { .. }))
    };
    side.until_logged(main, moved).await;
}

/// What `notice` keeps of a fork, read on `side` at the path it gives.
fn recorded(side: &Side, notice: &ForkNotice) -> Vec<ForkItem> {
    let path = notice.text.rsplit(' ').next().unwrap();
    let items = std::fs::read(home_at(side.node.root()).expand(path)).unwrap();
    assert_eq!(ContentHash::of(&items), notice.record.items);
    let items = serde_json::Deserializer::from_slice(&items).into_iter();
    items.collect::<Result<_, _>>().unwrap()
}

/// The entries of `session` in the commits among `items`.
fn entries_of(items: Vec<ForkItem>, session: SessionId) -> Vec<Entry> {
    let appended = items.into_iter().filter_map(|item| match item {
        ForkItem::Commit(TreeCommit {
            change:
                TreeChange::Appended {
                    session: other,
                    entries,
                },
            ..
        }) if other == session => Some(entries),
        _ => None,
    });
    appended.flatten().collect()
}

/// The node that holds a tree runs a script for it and is lost to the other, which takes the tree
/// over. Both go on: the first ends the script, answers, hears of the owner and creates a child;
/// the second closes what was open, answers what the owner had written before, and creates a child
/// of the same name. Once the first is back, it keeps nothing of its own, and the second is told
/// all of it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_tree_taken_over_goes_on_and_hears_what_was_done_without_it() {
    let (mesh, mut first, mut second) = two_nodes().await;
    let main = second.open("main").await;
    first.node.follows(&second.node).await;
    second.say(main.id, "deploy it").await;
    let go = second.node.root().join("go");
    let script = format!(
        "while [ ! -e '{}' ]; do sleep 0.05; done; echo deployed",
        go.display()
    );
    let deploy = calls(vec![shell(&script)]);
    second.asked("deploy it").await.respond(deploy);
    let started = |body: &EntryBody| matches!(body, EntryBody::ToolCallStarted { .. });
    first.until_logged(main.id, started).await;
    first.say(main.id, "update the README").await;
    let arrived_there = async {
        while second.node.store.pending(main.id).await.unwrap().is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::time::timeout(PATIENCE, arrived_there).await.unwrap();
    part(&mesh, &first.node, &second.node);

    std::fs::write(&go, "").unwrap();
    goes_on_alone(&mut second, main.id).await;
    let done_there = second.log(main.id).await;
    let docs_there = second.node.kernel.find_session("main/docs").await.unwrap();

    // Nothing changes until the owner names it.
    let copied = first.log(main.id).await;
    let until = copied.last().map(|entry| entry.at);
    assert_eq!(listed(&first, &second).await, until);
    assert_eq!(first.log(main.id).await, copied);
    assert_eq!(first.take_over("main").await, until);

    let asked = first.asked("update the README").await;
    asked.respond(calls(vec![send("docs", "write it here")]));
    let on_it = first.asked("update the README").await;
    on_it.respond(reply("On it."));
    let written = first.asked("write it here").await;
    written.respond(reply("written here"));
    first.asked("written here").await.respond(reply("Done."));
    first.until(main.id, is_idle).await;
    let log = first.log(main.id).await;
    let taken = takeover(&log);
    assert_eq!((taken.holder, taken.removed), (&node_of(&second), false));
    assert!(taken.before.starts_with(&copied));
    // What the owner had written has it go on.
    let closed = taken.before.last().map(|entry| &entry.body);
    assert!(matches!(
        closed,
        Some(EntryBody::RunEnded {
            end: RunEnd::Continued,
            ..
        })
    ));
    assert_eq!(unknown(&log), "interrupted before its outcome was recorded");

    mend(&mesh, &first.node, &second.node);
    let told = first.asked("You ran `shell_exec`").await;
    let of_it = [
        "`): ok",
        "The owner wrote: \"update the README\"",
        "You ran `session_send` (`docs`, `write it there`): ok",
        "You replied: \"Deployed.\"",
        "`docs` wrote to you: \"written\"",
        "The owner set your working directory to",
        "Your child Session `docs`, which you created there and which does not exist any more:",
        "- You wrote to it: \"write it there\"",
        "- It replied: \"written\"",
    ];
    for thing in of_it {
        assert!(told.contains(thing), "{thing}");
    }
    told.respond(reply("noted"));
    first.until(main.id, is_idle).await;

    // The record has each of its entries as it was.
    let log = first.log(main.id).await;
    let [(event, notice)] = notices(&log)[..] else {
        panic!("it was told once")
    };
    assert_eq!(event.source, EventSource::FormerHolder(node_of(&second)));
    assert!(notice.by_children);
    let recorded = entries_of(recorded(&first, notice), main.id);
    assert_eq!(recorded, done_there[copied.len()..]);

    followed(&second.node, &first.node).await;
    let docs = second.node.kernel.find_session("main/docs").await.unwrap();
    assert_ne!(docs.id, docs_there.id);
    let gone = second.node.kernel.subscribe(docs_there.id).await;
    assert!(matches!(gone, Err(KernelError::UnknownSession(_))));
    assert!(!second.is_asked());
    stop([second, first]).await;
}

/// The node that held a tree stops after it kept what it had done and before it cut that out of the
/// tree. Started again it does both, and tells of it once.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_fork_is_told_once_though_its_node_stops_in_the_middle() {
    let (mesh, mut first, mut second) = two_nodes().await;
    let main = second.open("main").await;
    first.node.follows(&second.node).await;
    part(&mesh, &first.node, &second.node);
    second.say(main.id, "work on it").await;
    second
        .asked("work on it")
        .await
        .respond(reply("done there"));
    second.until(main.id, is_idle).await;
    first.take_over("main").await;
    first
        .until_logged(main.id, |body| body.taken_over_at().is_some())
        .await;

    let database = refuse(&second, "DELETE ON tree_commits");
    mend(&mesh, &first.node, &second.node);
    until_elsewhere(&second, main.id, |there| there.copy.stopped.is_some()).await;
    assert!(!first.is_asked());
    let second = second.restart(&mesh, || allow(&database)).await;
    let told = first.asked("You replied: \"done there\"").await;
    told.respond(reply("noted"));
    first.until(main.id, is_idle).await;
    assert_eq!(notices(&first.log(main.id).await).len(), 1);
    followed(&second.node, &first.node).await;
    stop([second, first]).await;
}

/// The owner writes a child that only the node before had, and is not read there any more. The tree
/// is told of it where it goes on, and has all of what they wrote with its file.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn what_was_still_unread_in_a_fork_is_told_and_kept_whole() {
    let (mesh, mut first, mut second) = two_nodes().await;
    let main = second.open("main").await;
    first.node.follows(&second.node).await;
    part(&mesh, &first.node, &second.node);
    second.say(main.id, "work on it").await;
    let asked = second.asked("work on it").await;
    asked.respond(calls(vec![send("docs", "write it down")]));
    second.asked("work on it").await.respond(reply("waiting"));
    let _writing = second.asked("write it down").await;
    let kernel = &second.node.kernel;
    let docs = kernel.find_session("main/docs").await.unwrap();
    let note = kernel.store_attachment("note.txt".into(), b"the flag is new");
    let note = note.await.unwrap();
    let text = "mention the new flag ".repeat(100);
    let said = kernel.submit(docs.id, EventId::new(), text.clone(), vec![note.clone()]);
    assert_eq!(said.await.unwrap(), Accepted::New);

    first.take_over("main").await;
    mend(&mesh, &first.node, &second.node);
    let told = first.asked("Still unread there:").await;
    assert!(told.contains("- The owner wrote to `docs`: \"mention the new flag"));
    told.respond(reply("noted"));
    first.until(main.id, is_idle).await;
    let log = first.log(main.id).await;
    let [(_, notice)] = notices(&log)[..] else {
        panic!("it was told once")
    };
    let items = recorded(&first, notice).into_iter();
    let unread = items.filter_map(|item| match item {
        ForkItem::Unread(event) => Some((event.session, event.body)),
        ForkItem::Commit(_) => None,
    });
    let unread: Vec<_> = unread.collect();
    let [
        (
            session,
            EventBody::UserMessage {
                text: kept,
                attachments,
                ..
            },
        ),
    ] = &unread[..]
    else {
        panic!("it is one message: {unread:?}")
    };
    assert_eq!((*session, kept), (docs.id, &text));
    assert_eq!(attachments[..], *std::slice::from_ref(&note));
    let file = first.node.store.held_blob(&note.content()).await.unwrap();
    assert_eq!(file.as_deref(), Some(&b"the flag is new"[..]));
    followed(&second.node, &first.node).await;
    stop([second, first]).await;
}

/// A node that only started again before it heard of the takeover has nothing to tell: what it
/// wrote closed the Run, as the Log says where the tree went on as well.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_node_that_only_started_again_tells_nothing() {
    let (mesh, mut first, mut second) = two_nodes().await;
    let main = second.open("main").await;
    first.node.follows(&second.node).await;
    second.say(main.id, "work on it").await;
    let asked = second.asked("work on it").await;
    let attempt = |body: &EntryBody| matches!(body, EntryBody::AttemptStarted { .. });
    first.until_logged(main.id, attempt).await;
    let copied = first.log(main.id).await.len();
    let nodes = [&first, &second].map(|side| node_of(side).id);
    part(&mesh, &first.node, &second.node);
    let second = second.restart(&mesh, || apart(&mesh, nodes)).await;
    drop(asked);
    let ended = |body: &EntryBody| matches!(body, EntryBody::RunEnded { .. });
    second.until_logged(main.id, ended).await;
    assert!(second.log(main.id).await.len() > copied);
    first.take_over("main").await;
    first
        .until_logged(main.id, |body| body.taken_over_at().is_some())
        .await;
    mend(&mesh, &first.node, &second.node);
    followed(&second.node, &first.node).await;
    // Whatever it told would have come before this.
    second.say(main.id, "go on").await;
    first.asked("go on").await.respond(reply("here"));
    first.until(main.id, is_idle).await;
    assert!(notices(&first.log(main.id).await).is_empty());
    stop([second, first]).await;
}

/// What waits at the node that held a tree goes to the other together with what that node had done,
/// after it, and not before anything the other did has arrived.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn inputs_that_waited_come_with_what_was_done_before_them() {
    let (mesh, first, mut second) = two_nodes().await;
    let main = second.open("main").await;
    first.node.follows(&second.node).await;
    part(&mesh, &first.node, &second.node);
    second.say(main.id, "work on it").await;
    let asked = second.asked("work on it").await;
    asked.respond(calls(vec![call("schedule_list", "{}")]));
    // Its Round goes on, so what the owner writes now waits.
    let unanswered = second.asked("work on it").await;
    second.say(main.id, "do it like that").await;
    let database = refuse(&first, "INSERT ON log WHEN NEW.epoch=2");
    first.take_over("main").await;
    let stopped = |state: &ActorState| matches!(state, ActorState::Stopped { .. });
    first.until(main.id, stopped).await;

    mend(&mesh, &first.node, &second.node);
    let nothing_yet = |there: &Elsewhere| {
        let held_up = there.held_up.as_ref();
        held_up.is_some_and(|held_up| held_up.inputs == 1 && held_up.cause == HeldUpCause::Unheard)
    };
    until_elsewhere(&second, main.id, nothing_yet).await;
    assert!(first.node.store.pending(main.id).await.unwrap().is_empty());
    let mut first = first.restart(&mesh, || allow(&database)).await;
    let told = first.asked("do it like that").await;
    let order = |text: &str| {
        let messages = told.request.messages.iter();
        let mut messages = messages.map(|message| message.joined_text());
        messages.position(|message| message.contains(text)).unwrap()
    };
    assert!(order("You ran `schedule_list`: ok") < order("do it like that"));
    told.respond(reply("like that"));
    first.until(main.id, is_idle).await;
    followed(&second.node, &first.node).await;
    drop(unanswered);
    stop([second, first]).await;
}

/// Before a tool runs, its start is recorded where it runs. That may not have reached the node that
/// takes the tree over, which therefore does not say that the call was not made.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_call_whose_start_had_not_arrived_may_have_been_made() {
    let (mesh, first, mut second) = two_nodes().await;
    let main = second.open("main").await;
    first.node.follows(&second.node).await;
    let starts = "INSERT ON log WHEN json_extract(NEW.body,'$.kind')='tool_call_started'";
    let _database = refuse(&second, starts);
    second.say(main.id, "work on it").await;
    let asked = second.asked("work on it").await;
    asked.respond(calls(vec![shell("true"), call("schedule_list", "{}")]));
    let settled = |body: &EntryBody| matches!(body, EntryBody::AttemptSettled { .. });
    first.until_logged(main.id, settled).await;
    part(&mesh, &first.node, &second.node);
    first.take_over("main").await;
    first
        .until_logged(main.id, |body| body.taken_over_at().is_some())
        .await;
    let log = first.log(main.id).await;
    let unseen = "it is not known whether this call started: nothing more had arrived from the machine you were on";
    assert_eq!(unknown(&log), unseen);
    // A call that changes nothing by itself can be made again.
    let retryable = |entry: &Entry| match &entry.body {
        EntryBody::ToolCallSettled {
            result:
                StoredOutcome {
                    outcome: Settlement::Failed { failure },
                    ..
                },
            ..
        } => Some(failure.retryable),
        _ => None,
    };
    assert_eq!(log.iter().find_map(retryable), Some(true));
    stop([second, first]).await;
}

/// A call that names the node it is on runs there as if it named none. So once the tree is taken
/// over, the control plane tells what such a registration came to, though its result was lost.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_registration_by_a_call_that_named_its_own_node_is_known_after_a_takeover() {
    let (mesh, first, mut second) = two_nodes().await;
    let main = second.open("main").await;
    first.node.follows(&second.node).await;
    let settles = "INSERT ON log WHEN json_extract(NEW.body,'$.kind')='tool_call_settled'";
    let _database = refuse(&second, settles);
    std::fs::write(second.node.root().join("AGENTS.md"), "Be brief").unwrap();
    second.say(main.id, "work on it").await;
    let apply = json!({"reason": "note it", "node": "second"});
    let apply = call("self_apply", &apply.to_string());
    let asked = second.asked("work on it").await;
    asked.respond(calls(vec![apply.clone()]));
    let stopped = |state: &ActorState| matches!(state, ActorState::Stopped { .. });
    second.until(main.id, stopped).await;
    let started = |body: &EntryBody| {
        let own = |executor: &Executor| matches!(executor, Executor::Local { .. });
        matches!(body, EntryBody::ToolCallStarted { executor, .. } if own(executor))
    };
    first.until_logged(main.id, started).await;
    first.node.follows(&second.node).await;
    part(&mesh, &first.node, &second.node);
    first.take_over("main").await;
    let settled = |body: &EntryBody| matches!(body, EntryBody::ToolCallSettled { .. });
    let entry = first.until_logged(main.id, settled).await;
    let latest = first.node.store.control_plane().await.unwrap();
    let registration = format!("registration {}", latest.registration.unwrap());
    assert!(
        matches!(&entry.body, EntryBody::ToolCallSettled { result: StoredOutcome { outcome: Settlement::Ok, content, .. }, .. } if content.contains(&registration)),
        "{entry:?}"
    );
    stop([second, first]).await;
}

/// A plugin's tools, which change nothing.
struct Reads;

#[async_trait]
impl Tools for Reads {
    async fn call(&self, _: CallContext, _: &ToolSpec, _: Map<String, Value>) -> Outcome {
        Outcome::Ok {
            value: "looked".into(),
            images: Vec::new(),
            outgoing: None,
        }
    }
}

/// A node with a plugin whose tool `look_up` only reads, in the place of `side`.
async fn with_a_plugin_that_reads(mesh: &Mesh, side: Side) -> Side {
    let (asking, prompts) = provider();
    let look_up = ToolSpec {
        name: "look_up".into(),
        description: "Look something up".into(),
        input_schema: InputSchema::parse(&json!({
            "type": "object",
            "properties": {},
            "additionalProperties": false,
        }))
        .unwrap(),
        effect: Effect::ReadOnly,
    };
    let loaded = Loaded {
        tools: Some(LoadedTools {
            specs: vec![look_up],
            adapter: Arc::new(Reads),
        }),
        ..fixture(asking, ScriptedProvider::new(vec![]))
    };
    let home = side.node.stop().await;
    let node = space::start_with(mesh, home, factory_runtime(loaded)).await;
    Side::new(node, prompts)
}

/// What a call came to is told alike by the node that takes its tree over, whether the record that
/// it started had arrived or only that it ended had not: one that only reads can be made again,
/// though its plugin is not there, and one that registered something did.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_call_is_settled_alike_whether_its_start_had_arrived_or_not() {
    for missing in ["tool_call_started", "tool_call_settled"] {
        let (mesh, first, second) = two_nodes().await;
        let mut second = with_a_plugin_that_reads(&mesh, second).await;
        std::fs::write(second.node.root().join("AGENTS.md"), "Be brief.").unwrap();
        let not_taken = format!("INSERT ON log WHEN json_extract(NEW.body,'$.kind')='{missing}'");
        let database = refuse(&first, &not_taken);
        let (mut trees, mut unanswered) = (Vec::new(), Vec::new());
        for (name, proposed) in [
            ("reads", call("look_up", "{}")),
            ("registers", call("self_apply", r#"{"reason":"Be brief"}"#)),
        ] {
            let session = second.open(name).await;
            first.node.follows(&second.node).await;
            second.say(session.id, name).await;
            second.asked(name).await.respond(calls(vec![proposed]));
            // It is asked again once the call ended there.
            unanswered.push(second.asked(name).await);
            until_elsewhere(&first, session.id, |there| there.copy.stopped.is_some()).await;
            trees.push((name, session.id));
        }
        part(&mesh, &first.node, &second.node);
        allow(&database);
        let mut outcomes = Vec::new();
        for (name, session) in trees {
            first.take_over(name).await;
            let ended = |body: &EntryBody| matches!(body, EntryBody::ToolCallSettled { .. });
            let entry = first.until_logged(session, ended).await;
            let EntryBody::ToolCallSettled {
                result: StoredOutcome {
                    outcome, content, ..
                },
                ..
            } = entry.body
            else {
                panic!("it is a settlement")
            };
            outcomes.push((outcome, content));
        }
        let [(read, _), (registered, says)] = &outcomes[..] else {
            panic!("there were two")
        };
        assert!(
            matches!(read, Settlement::Failed { failure } if failure.retryable),
            "{missing}: {read:?}"
        );
        assert_eq!(*registered, Settlement::Ok, "{missing}: {says}");
        assert!(says.contains("registration 2"), "{missing}: {says}");
        stop([second, first]).await;
    }
}

/// Three nodes of one Space, the first of which leads the control plane.
async fn three_nodes() -> (Mesh, [Side; 3]) {
    let (mesh, first, second) = two_nodes().await;
    let home = tempfile::tempdir().unwrap();
    space::join(&mesh, &first.node, home.path(), "third").await;
    let (asking, prompts) = provider();
    let third = Side::new(space::start(&mesh, home, asking).await, prompts);
    (mesh, [first, second, third])
}

/// Three nodes that no longer reach each other, the last two of which each went on with the tree of
/// `main` from the same point: the second held it, and the third took it over.
async fn taken_over_and_lost() -> (Mesh, [Side; 3], SessionRecord) {
    let (mesh, [first, mut second, mut third]) = three_nodes().await;
    let main = second.open("main").await;
    for side in [&first, &third] {
        side.node.follows(&second.node).await;
    }
    second.say(main.id, "work on it").await;
    second.asked("work on it").await.respond(reply("working"));
    second.until(main.id, is_idle).await;
    for side in [&first, &third] {
        followed(&side.node, &second.node).await;
    }
    for side in [&first, &third] {
        part(&mesh, &side.node, &second.node);
    }
    second.say(main.id, "and then").await;
    second
        .asked("and then")
        .await
        .respond(reply("there is more"));
    second.until(main.id, is_idle).await;

    // The first node takes nothing of what the third does, and then hears no more of it.
    let database = refuse(&first, "INSERT ON log WHEN NEW.epoch=2");
    third.take_over("main").await;
    until_elsewhere(&first, main.id, |there| there.copy.stopped.is_some()).await;
    part(&mesh, &first.node, &third.node);
    allow(&database);
    third.say(main.id, "what now").await;
    third
        .asked("what now")
        .await
        .respond(reply("I went on here"));
    third.until(main.id, is_idle).await;
    (mesh, [first, second, third], main)
}

/// A node takes a tree over that another node it is connected with had followed further. It says
/// how far that is, and goes on from there; the node that held the tree has nothing to tell.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_takeover_goes_on_from_the_furthest_copy_in_reach() {
    let (mesh, [first, mut second, third]) = three_nodes().await;
    let main = second.open("main").await;
    for side in [&first, &third] {
        side.node.follows(&second.node).await;
    }
    part(&mesh, &first.node, &second.node);
    second.say(main.id, "work on it").await;
    second.asked("work on it").await.respond(reply("done"));
    second.until(main.id, is_idle).await;
    followed(&third.node, &second.node).await;
    part(&mesh, &third.node, &second.node);
    let done = second.log(main.id).await;
    assert!(first.log(main.id).await.is_empty());

    let until = done.last().map(|entry| entry.at);
    assert_eq!(listed(&first, &second).await, until);
    assert_eq!(first.take_over("main").await, until);
    let went_on = |body: &EntryBody| body.taken_over_at().is_some();
    first.until_logged(main.id, went_on).await;
    assert_eq!(takeover(&first.log(main.id).await).before, done);
    for side in [&first, &third] {
        mend(&mesh, &side.node, &second.node);
    }
    for side in [&second, &third] {
        followed(&side.node, &first.node).await;
    }
    assert!(notices(&first.log(main.id).await).is_empty());
    for side in [third, second, first] {
        side.node.stop().await;
    }
}

/// Three nodes, the second of which holds the tree of `main` and is out of reach of the others. The
/// third is to take the tree over, and stops as it asks the first for what more that has of it.
async fn about_to_take_over() -> (Mesh, [Side; 3], SessionRecord, Arc<Pause>) {
    let (mesh, [first, mut second, third]) = three_nodes().await;
    let main = second.open("main").await;
    second.say(main.id, "work on it").await;
    second.asked("work on it").await.respond(reply("working"));
    second.until(main.id, is_idle).await;
    for side in [&first, &third] {
        followed(&side.node, &second.node).await;
        part(&mesh, &side.node, &second.node);
    }
    let asks = mesh.pause_request(node_of(&third).id, node_of(&first).id);
    (mesh, [first, second, third], main, asks)
}

/// Take the tree of `main` over on `side`, which stops at `asks`, and do what is to come meanwhile;
/// why it was not taken over.
async fn refused_after(side: &Side, asks: &Pause, meanwhile: impl Future<Output = ()>) -> String {
    let meanwhile = async {
        asks.reached.notified().await;
        meanwhile.await;
        asks.resume.notify_one();
    };
    let taken = side.node.kernel.take_over(CommandId::new(), "main");
    let taken = tokio::time::timeout(PATIENCE, futures_util::future::join(taken, meanwhile));
    taken.await.unwrap().0.unwrap_err().to_string()
}

/// The node that holds a tree comes back into reach while another looks for what more there is of
/// the tree to take it over. The tree stays, for it can come by itself.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_tree_whose_holder_comes_back_is_not_taken_over() {
    let (mesh, [first, second, third], main, asks) = about_to_take_over().await;
    let back = async { mend(&mesh, &second.node, &third.node) };
    assert_eq!(
        refused_after(&third, &asks, back).await,
        "`main` is on `second`, which is connected. Have it come here itself: run `enco roam main third`. If it cannot, stop Enco on `second` first."
    );
    assert_eq!(second.state(main.id).await, ActorState::Idle);
    for side in [third, second, first] {
        side.node.stop().await;
    }
}

/// While a node looks for what more there is of a tree to take it over, another takes it over and
/// has it go back. The owner did not ask for that hold of it to end, so it goes on.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_takeover_ends_only_the_hold_it_was_asked_for() {
    let (mesh, [first, second, third], main, asks) = about_to_take_over().await;
    let holder = |name: &'static str| move |there: &Elsewhere| there.holder.name.as_str() == name;
    let there_and_back = async {
        first.take_over("main").await;
        until_elsewhere(&third, main.id, holder("first")).await;
        mend(&mesh, &first.node, &second.node);
        followed(&second.node, &first.node).await;
        first.roam(main.id, "second").await;
        until_elsewhere(&third, main.id, holder("second")).await;
    };
    assert_eq!(
        refused_after(&third, &asks, there_and_back).await,
        "`main` is on `second` now: that came first"
    );
    assert_eq!(second.state(main.id).await, ActorState::Idle);
    for side in [third, second, first] {
        side.node.stop().await;
    }
}

/// The owner asks a node that only followed a tree to go back to what a takeover left out, and then
/// speaks to it. What they asked for goes with what it went back to; what they said is answered
/// where the tree went on, with everything that was said there.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_request_to_go_back_goes_with_what_a_takeover_left_out() {
    let (mesh, [mut first, mut second, third]) = three_nodes().await;
    let main = second.open("main").await;
    for side in [&first, &third] {
        side.node.follows(&second.node).await;
    }
    second.say(main.id, "work on it").await;
    second.asked("work on it").await.respond(reply("working"));
    second.until(main.id, is_idle).await;
    followed(&first.node, &second.node).await;
    for side in [&second, &third] {
        part(&mesh, &first.node, &side.node);
    }
    let shared = second.log(main.id).await.len();
    second.say(main.id, "and then").await;
    let asked = second.asked("and then").await;
    asked.respond(reply("there is more"));
    second.until(main.id, is_idle).await;
    followed(&third.node, &second.node).await;
    part(&mesh, &second.node, &third.node);

    first.take_over("main").await;
    for (said, answer) in [("what now", "this"), ("what else", "that")] {
        first.say(main.id, said).await;
        first.asked(said).await.respond(reply(answer));
        first.until(main.id, is_idle).await;
    }
    let more = third.log(main.id).await[shared].pos;
    let kernel = &third.node.kernel;
    let back = kernel.backtrack(main.id, EventId::new(), Some(more)).await;
    assert_eq!(back.unwrap(), Accepted::New);
    third.say(main.id, "are you there").await;
    mend(&mesh, &first.node, &third.node);
    let asked = first.asked("are you there").await;
    for said in ["working", "what now", "this", "what else", "that"] {
        assert!(asked.contains(said), "{said}");
    }
    asked.respond(reply("here"));
    first.until(main.id, is_idle).await;
    followed(&third.node, &first.node).await;
    assert!(third.node.store.pending(main.id).await.unwrap().is_empty());
    for side in [third, second, first] {
        side.node.stop().await;
    }
}

/// The node that held the tree first takes it back from the one that is out of reach. It goes on
/// from its own end and tells nothing; the other tells what it did, though the numbers of its
/// commits are the same. In the end all three have the same.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_tree_taken_over_and_taken_back_is_the_same_on_every_node() {
    let (mesh, [mut first, mut second, mut third], main) = taken_over_and_lost().await;
    mend(&mesh, &first.node, &second.node);
    second.node.follows(&first.node).await;
    second.take_over("main").await;
    second.say(main.id, "are you there").await;
    let back = second.asked("are you there").await;
    assert!(back.contains("there is more"));
    back.respond(reply("still here"));
    second.until(main.id, is_idle).await;

    for side in [&first, &second] {
        mend(&mesh, &side.node, &third.node);
    }
    let told = second.asked("You replied: \"I went on here\"").await;
    told.respond(reply("noted"));
    second.until(main.id, is_idle).await;
    let log = second.log(main.id).await;
    let [(event, _)] = notices(&log)[..] else {
        panic!("it was told once")
    };
    assert_eq!(event.source, EventSource::FormerHolder(node_of(&third)));
    for side in [&first, &third] {
        followed(&side.node, &second.node).await;
    }
    assert!(!first.is_asked() && !third.is_asked());
    for side in [third, second, first] {
        side.node.stop().await;
    }
}

/// The third node takes the tree over from where both others went on, having neither. Each of them
/// tells what it did itself, once, and in the end all three have the same.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn each_node_that_held_a_tree_tells_what_it_did_itself() {
    let (mesh, [mut first, mut second, mut third], main) = taken_over_and_lost().await;
    first.take_over("main").await;
    let went_on = |body: &EntryBody| body.taken_over_at().is_some();
    first.until_logged(main.id, went_on).await;
    let mut told = Vec::new();
    for (side, did) in [
        (&second, "You replied: \"there is more\""),
        (&third, "You replied: \"I went on here\""),
    ] {
        mend(&mesh, &first.node, &side.node);
        first.asked(did).await.respond(reply("noted"));
        first.until(main.id, is_idle).await;
        told.push(EventSource::FormerHolder(node_of(side)));
    }
    mend(&mesh, &second.node, &third.node);
    let log = first.log(main.id).await;
    let notices = notices(&log);
    let sources: Vec<_> = notices.iter().map(|(event, _)| &event.source).collect();
    assert_eq!(sources, told.iter().collect::<Vec<_>>());
    for side in [&second, &third] {
        followed(&side.node, &first.node).await;
    }
    assert!(!second.is_asked() && !third.is_asked());
    for side in [third, second, first] {
        side.node.stop().await;
    }
}

/// A tree is taken over as it leaves for the same node, before the control plane heard that it
/// does. The change it asked for comes too late and changes nothing. The node it was on lets go of
/// it, which is no failure there, has nothing to tell, and can have it back.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_tree_taken_over_as_it_leaves_is_let_go_of() {
    let (mesh, mut first, mut second) = two_nodes().await;
    let main = second.open("main").await;
    let change = about_to_change(&mesh, &first, &mut second, main.id).await;
    part(&mesh, &first.node, &second.node);
    first.take_over("main").await;
    // The child was interrupted, which its parent hears of.
    first.asked("waiting").await.respond(reply("noted"));
    first.until(main.id, is_idle).await;
    mend(&mesh, &first.node, &second.node);
    change.resume.notify_one();
    let let_go = async {
        while !sessions_here(&second.node.kernel).await.is_empty() {
            tokio::task::yield_now().await;
        }
    };
    tokio::time::timeout(PATIENCE, let_go).await.unwrap();
    followed(&second.node, &first.node).await;
    first.roam(main.id, "second").await;
    second.say(main.id, "are you there").await;
    second.asked("are you there").await.respond(reply("here"));
    second.until(main.id, is_idle).await;
    let log = second.log(main.id).await;
    assert!(notices(&log).is_empty());
    let changed = log.iter().filter(|entry| arrived(&entry.body));
    assert_eq!(changed.count(), 2);
    stop([second, first]).await;
}

/// A tree went to a node that was lost before it wrote anything there. Whoever takes it over says
/// that this node could not be reached, and not the one where the Log was last written, which is
/// connected.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_takeover_names_the_node_that_held_the_tree() {
    let (mesh, [first, mut second, third]) = three_nodes().await;
    let main = second.open("main").await;
    for side in [&first, &third] {
        side.node.follows(&second.node).await;
    }
    second.say(main.id, "work on it").await;
    let _database = refuse(&third, "INSERT ON log WHEN NEW.epoch=2");
    let asked = second.asked("work on it").await;
    asked.respond(calls(vec![self::go("third")]));
    let stopped = |state: &ActorState| matches!(state, ActorState::Stopped { .. });
    third.until(main.id, stopped).await;
    first.node.follows(&third.node).await;
    for side in [&first, &second] {
        part(&mesh, &side.node, &third.node);
    }
    first.take_over("main").await;
    first
        .until_logged(main.id, |body| body.taken_over_at().is_some())
        .await;
    let log = first.log(main.id).await;
    let taken = takeover(&log);
    assert_eq!(
        (taken.holder, taken.from),
        (&node_of(&third), &node_of(&second))
    );
    for side in [third, second, first] {
        side.node.stop().await;
    }
}

/// A copy that stopped for want of what its holder could not give is taken over where it ends. Once
/// the tree has another holder it follows again.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_copy_that_stopped_is_taken_over_and_follows_the_next_holder() {
    let (mesh, mut first, mut second) = two_nodes().await;
    let main = second.open("main").await;
    first.node.follows(&second.node).await;
    let kernel = &second.node.kernel;
    let note = kernel.store_attachment("note.txt".into(), b"note");
    let note = note.await.unwrap();
    let blob = second.node.store.blob_path(&note.content());
    // Neither there nor gone: a directory in its place cannot be read.
    std::fs::remove_file(&blob).unwrap();
    std::fs::create_dir(&blob).unwrap();
    let said = kernel.submit(main.id, EventId::new(), "read it".into(), vec![note]);
    assert_eq!(said.await.unwrap(), Accepted::New);
    second.asked("read it").await.respond(reply("read"));
    until_elsewhere(&first, main.id, |there| there.copy.stopped.is_some()).await;
    std::fs::remove_dir(&blob).unwrap();
    std::fs::write(&blob, b"note").unwrap();
    part(&mesh, &first.node, &second.node);
    first.take_over("main").await;
    mend(&mesh, &first.node, &second.node);
    first
        .asked("The owner wrote: \"read it\"")
        .await
        .respond(reply("noted"));
    first.until(main.id, is_idle).await;

    first.roam(main.id, "second").await;
    second.until_logged(main.id, arrived).await;
    second.say(main.id, "go on").await;
    second.asked("go on").await.respond(reply("here"));
    second.until(main.id, is_idle).await;
    followed(&first.node, &second.node).await;
    stop([second, first]).await;
}

/// A tree is taken over only as a whole and from a node that is out of reach. One whose node was
/// removed from the Space is, and what waited for that node goes on here.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_tree_is_taken_over_as_a_whole_from_a_node_that_is_gone() {
    let (mesh, mut first, mut second) = two_nodes().await;
    let main = second.open("main").await;
    first.node.follows(&second.node).await;
    second.say(main.id, "work on it").await;
    let delegated = calls(vec![send("research", "look into it")]);
    second.asked("work on it").await.respond(delegated);
    second.asked("work on it").await.respond(reply("waiting"));
    second
        .asked("look into it")
        .await
        .respond(reply("found it"));
    second.asked("found it").await.respond(reply("done"));
    second.until(main.id, is_idle).await;
    followed(&first.node, &second.node).await;

    let refused = async |kernel: &Kernel, session: &str| {
        let refused = kernel.take_over(CommandId::new(), session).await;
        refused.unwrap_err().to_string()
    };
    assert_eq!(
        refused(&first.node.kernel, "main").await,
        "`main` is on `second`, which is connected. Have it come here itself: run `enco roam main first`. If it cannot, stop Enco on `second` first."
    );
    assert_eq!(
        refused(&first.node.kernel, "main/research").await,
        "`main/research` goes where `main` goes: take over `main` instead"
    );
    let again = second.node.kernel.take_over(CommandId::new(), "main");
    let (_, already) = again.await.unwrap();
    assert_eq!(already, Takeover::Already);
    for side in [&first, &second] {
        let holders = side.node.kernel.takeover_candidates().await;
        assert_eq!(holders.unwrap(), []);
    }

    let removed = first.node.membership.remove(&node_of(&second).name).await;
    removed.unwrap();
    // The link lets go of a member that was removed; a mesh knows nothing of members.
    part(&mesh, &first.node, &second.node);
    first.say(main.id, "are you there").await;
    first.take_over("main").await;
    first.asked("are you there").await.respond(reply("here"));
    first.until(main.id, is_idle).await;
    let log = first.log(main.id).await;
    let taken = takeover(&log);
    assert_eq!((taken.holder, taken.removed), (&node_of(&second), true));
    stop([second, first]).await;
}
