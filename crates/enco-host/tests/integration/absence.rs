//! A node loses contact with its Space. It stops by itself, and another goes on with the trees it
//! held as soon as there is something to do in them. Nodes over a mesh, with a kernel each, in the
//! time of the test; every request to a model waits for the test.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "test helpers fail by panicking"
)]
use crate::support::{
    sides::*,
    space::{self, apply, followed, mend, part, write_configuration},
    *,
};
use enco_core::*;
use enco_host::{
    link::Apart,
    membership::Declaration,
    status::{AttentionKind, HostBuild, NodeOverview, OwnerAt},
};
use enco_kernel::*;
use enco_space::RelayChange;
use std::time::Duration;

/// Longer than a node that is often offline may be away before another goes on with what it held.
const LAPTOP_GONE: Duration = Duration::from_secs(45);
/// Longer than one that is meant to be there may be.
const GONE: Duration = Duration::from_mins(16);

/// Two nodes that are there all the time, the first of which votes alone, and a laptop.
struct Scene {
    mesh: Mesh,
    first: Side,
    second: Side,
    laptop: Side,
}

/// Have `side` declare `declaration` of itself; whether that came about.
async fn declare(side: &Side, declaration: Declaration) -> bool {
    side.node.own_record.declare(declaration).await.is_ok()
}

/// Have `second` declare `declaration` of itself, which `first` decides; `second` hears of nothing,
/// for the two are parted by then.
async fn declare_unheard(mesh: &Mesh, first: &Side, second: &Side, declaration: Declaration) {
    // The one that decides hears what the other declares, and can tell it nothing any more.
    mesh.part(id(first), id(second), Apart::Dialing { failed: None });
    let mut applied = first.node.store.applied();
    applied.mark_unchanged();
    let decided = async {
        applied.changed().await.unwrap();
        part(mesh, &first.node, &second.node);
    };
    let (declared, ()) = tokio::join!(declare(second, declaration), decided);
    assert!(!declared);
}

async fn declare_uptime(side: &Side, uptime: Uptime) -> bool {
    let declaration = Declaration {
        uptime: Some(uptime),
        ..Declaration::default()
    };
    declare(side, declaration).await
}

async fn declare_often_offline(side: &Side) -> bool {
    declare_uptime(side, Uptime::OftenOffline).await
}

/// How `side` is out of contact.
fn lost(side: &Side) -> LostContact {
    side.node.store.contact().borrow().lost().unwrap()
}

/// Answer whatever the models of `side` are asked within some seconds.
async fn answer(side: &mut Side) {
    let answers = async {
        loop {
            side.prompts.recv().await.unwrap().respond(reply("noted"));
        }
    };
    let _ = tokio::time::timeout(Duration::from_secs(5), answers).await;
}

fn overview(side: &Side) -> NodeOverview {
    let build = HostBuild {
        version: "test".into(),
        revision: "test".into(),
    };
    let node = &side.node;
    NodeOverview::new(build, node.kernel.clone(), node.store.clone())
}

/// What `side` tells the owner who says something to `session` on its command line now.
async fn waits(side: &Side, session: SessionId) -> Option<String> {
    waits_read_by(side, session, Some(OwnerAt::CommandLine)).await
}

/// What `side` tells whoever says something to `session` where `owner` reads it, or others too.
async fn waits_read_by(side: &Side, session: SessionId, owner: Option<OwnerAt>) -> Option<String> {
    let waiting = overview(side).waiting(session, owner).await.unwrap();
    waiting.map(|waiting| waiting.note)
}

/// What there is for `side` to take over, as its command line lists it.
async fn listed(side: &Side) -> String {
    let holders = side.node.kernel.takeover_candidates().await.unwrap();
    overview(side).takeover_candidates(&holders, OwnerAt::CommandLine)
}

async fn scene() -> Scene {
    let (mesh, first, second) = two_nodes().await;
    let home = tempfile::tempdir().unwrap();
    space::join(&mesh, &first.node, home.path(), "laptop").await;
    let (asking, prompts) = provider();
    let laptop = Side::new(space::start(&mesh, home, asking).await, prompts);
    assert!(declare_often_offline(&laptop).await);
    for side in [&first, &second] {
        side.node.follows(&laptop.node).await;
    }
    Scene {
        mesh,
        first,
        second,
        laptop,
    }
}

fn id(side: &Side) -> NodeId {
    side.node.store.member().node
}

/// The first request to a model of either side that has `text` in it, with the side that got it.
async fn asked_at<'a>(mut sides: [&'a mut Side; 2], text: &str) -> (&'a mut Side, Prompt) {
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

/// Wait until `side` has an input waiting for `session`.
async fn until_waits(side: &Side, session: SessionId) {
    let waits = async {
        while side.node.store.pending(session).await.unwrap().is_empty() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    tokio::time::timeout(PATIENCE, waits).await.unwrap();
}

const PATIENCE: Duration = Duration::from_mins(2);

/// The node that holds the tree of `root`, as `side` has it.
async fn holder(side: &Side, root: SessionId) -> NodeId {
    let root = side.node.store.session(root).await.unwrap().unwrap();
    root.binding.node
}

/// The inputs that `log` records, in order.
fn inputs(log: &[Entry]) -> impl Iterator<Item = &Event> {
    log.iter().filter_map(|entry| entry.body.consumed())
}

/// What `log` says of what became of the nodes, in order: each node with what changed.
fn contacts(log: &[Entry]) -> Vec<(&NodeName, &ContactChange)> {
    let told = inputs(log).filter_map(|event| match &event.body {
        EventBody::Contact(notice) => Some((&notice.node.name, &notice.change)),
        _ => None,
    });
    told.collect()
}

/// The holder that `log` says the tree was taken over from because it was away; none when the log
/// says of no takeover, or of one by the owner.
fn left_absent(log: &[Entry]) -> Option<&NodeRef> {
    log.iter().find_map(|entry| match &entry.body {
        EntryBody::HolderChanged {
            cause:
                ArrivalCause::Takeover {
                    holder,
                    absent_since: Some(_),
                    ..
                },
            ..
        } => Some(holder),
        _ => None,
    })
}

fn is_idle(state: &ActorState) -> bool {
    *state == ActorState::Idle
}

impl Scene {
    /// Have the nodes run with the configuration `document`.
    async fn configure(&self, document: &serde_json::Value) {
        write_configuration(&self.first.node, document);
        apply(&self.first.node).await;
        for side in [&self.second, &self.laptop] {
            space::caught_up(&side.node, &self.first.node).await;
        }
    }

    /// Close the laptop: neither other node hears of it any more.
    fn close(&self) {
        part(&self.mesh, &self.first.node, &self.laptop.node);
        part(&self.mesh, &self.second.node, &self.laptop.node);
    }

    fn open(&self) {
        mend(&self.mesh, &self.first.node, &self.laptop.node);
        mend(&self.mesh, &self.second.node, &self.laptop.node);
    }

    async fn stop(self) {
        for side in [self.laptop, self.second, self.first] {
            side.node.stop().await;
        }
    }
}

/// The laptop is closed as `main` works and the owner has just added a sentence, while `notes` lies
/// idle. Another node goes on with `main` and has the sentence; `notes` stays. What the laptop
/// still had under way is written nowhere, and once it is back for good, `main` hears of it.
#[tokio::test(start_paused = true)]
async fn what_a_closed_laptop_was_doing_goes_on_elsewhere_with_what_was_said_to_it() {
    let mut scene = scene().await;
    let main = scene.laptop.open("main").await;
    let notes = scene.laptop.open("notes").await;
    scene.laptop.say(notes.id, "keep this").await;
    let kept = scene.laptop.asked("keep this").await;
    kept.respond(reply("kept"));
    scene.laptop.say(main.id, "write the report").await;
    let writing = scene.laptop.asked("write the report").await;
    scene.laptop.say(main.id, "and send it to Bob").await;
    for side in [&scene.first, &scene.second] {
        followed(&side.node, &scene.laptop.node).await;
        until_waits(side, main.id).await;
    }
    scene.close();

    let sides = [&mut scene.first, &mut scene.second];
    let (there, prompt) = asked_at(sides, "and send it to Bob").await;
    prompt.respond(reply("Sent to Bob."));
    there.until(main.id, is_idle).await;
    let log = there.log(main.id).await;
    assert_eq!(left_absent(&log).unwrap().id, id(&scene.laptop));
    // The owner's sentence has it go on, so nothing else tells it to.
    assert!(inputs(&log).all(|event| event.source != EventSource::Enco));
    let there = id(there);

    // The laptop goes nowhere with it: what it had under way stands at the door.
    let before = scene.laptop.log(main.id).await;
    writing.respond(reply("Written."));
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(scene.laptop.log(main.id).await, before);
    assert_eq!(holder(&scene.first, notes.id).await, id(&scene.laptop));

    scene.open();
    let sides = [&mut scene.first, &mut scene.second];
    tokio::time::sleep(Duration::from_mins(4)).await;
    let (told, back) = asked_at(sides, "Sent to Bob.").await;
    back.respond(reply("noted"));
    told.until(main.id, is_idle).await;
    let log = told.log(main.id).await;
    let laptop: NodeName = "laptop".parse().unwrap();
    assert_eq!(contacts(&log), [(&laptop, &ContactChange::Back)]);
    assert!(inputs(&log).all(|event| !matches!(event.body, EventBody::Fork(_))));
    assert_eq!(holder(&scene.laptop, main.id).await, there);
    scene.stop().await;
}

/// Work that was cut off goes on by itself, once: the Session leaves itself an input that says so.
/// What the owner had changed meanwhile, which waits for the Round to end, has it do nothing.
#[tokio::test(start_paused = true)]
async fn work_that_was_cut_off_goes_on_without_anyone_asking() {
    let mut scene = scene().await;
    let main = scene.laptop.open("main").await;
    scene.laptop.say(main.id, "write the report").await;
    let _writing = scene.laptop.asked("write the report").await;
    let profile = main.profile.clone();
    let kernel = &scene.laptop.node.kernel;
    kernel.set_profile(main.id, &profile).await.unwrap();
    for side in [&scene.first, &scene.second] {
        followed(&side.node, &scene.laptop.node).await;
        until_waits(side, main.id).await;
    }
    scene.close();
    let sides = [&mut scene.first, &mut scene.second];
    let (there, prompt) = asked_at(sides, "write the report").await;
    prompt.respond(reply("Here it is."));
    there.until(main.id, is_idle).await;
    let log = there.log(main.id).await;
    let told: Vec<_> = inputs(&log).skip(1).map(|event| &event.body).collect();
    let on = scene.laptop.node.store.node();
    let changed = EventBody::SetProfile { profile };
    assert_eq!(told, [&changed, &EventBody::WorkCutOff { on }]);
    scene.stop().await;
}

/// Of two children one works and the other waits for its turn as the laptop is closed, and `main`
/// waits for both. The one that waited gets its task elsewhere, and the parent hears that the other
/// was interrupted, from the child alone.
#[tokio::test(start_paused = true)]
async fn a_child_that_waited_for_its_turn_gets_its_task_elsewhere() {
    let mut scene = scene().await;
    let mut document = configuration();
    document["run"] = serde_json::json!({"max_concurrent_children": 1});
    scene.configure(&document).await;
    let main = scene.laptop.open("main").await;
    scene.laptop.say(main.id, "find out both").await;
    let asked = scene.laptop.asked("find out both").await;
    asked.respond(calls(vec![send("one", "ask one"), send("two", "ask two")]));
    let asked = scene.laptop.asked("find out both").await;
    asked.respond(reply("waiting"));
    let _one = scene.laptop.asked("ask one").await;
    let kernel = &scene.laptop.node.kernel;
    let two = kernel.find_session("main/two").await.unwrap();
    for side in [&scene.first, &scene.second] {
        followed(&side.node, &scene.laptop.node).await;
        until_waits(side, two.id).await;
    }
    scene.close();
    let sides = [&mut scene.first, &mut scene.second];
    let (there, prompt) = asked_at(sides, "ask two").await;
    prompt.respond(reply("two says yes"));
    // The parent hears of each on its own, or of both at once.
    let mut heard = there.asked("find out both").await;
    while !heard.contains("two says yes") {
        heard.respond(reply("noted"));
        heard = there.asked("find out both").await;
    }
    heard.respond(reply("Done."));
    there.until(main.id, is_idle).await;
    let one = there.node.kernel.find_session("main/one").await.unwrap();
    for (session, answers) in [(main.id, 2), (one.id, 0)] {
        let log = there.log(session).await;
        assert!(inputs(&log).all(|event| event.source != EventSource::Enco));
        let answered = |event: &&Event| matches!(event.source, EventSource::Child(_));
        assert_eq!(inputs(&log).filter(answered).count(), answers);
    }
    scene.stop().await;
}

/// A reminder comes due while its node is away: another gives it, on time and once. So it does when
/// the laptop set it after it had lost contact, and reaches one other node for a moment once its
/// time is up.
#[tokio::test(start_paused = true)]
async fn a_reminder_of_a_node_that_is_gone_is_given_by_another() {
    for set_out_of_contact in [false, true] {
        let mut scene = scene().await;
        let main = scene.laptop.open("main").await;
        for side in [&scene.first, &scene.second] {
            side.node.follows(&scene.laptop.node).await;
        }
        if set_out_of_contact {
            scene.close();
        }
        scene.laptop.say(main.id, "remind me").await;
        let asked = scene.laptop.asked("remind me").await;
        let log = scene.laptop.log(main.id).await;
        let due = inputs(&log).last().unwrap().received_at + Duration::from_mins(5);
        let arguments = serde_json::json!({"at": due, "message": "look into the oven"});
        asked.respond(calls(vec![call("schedule_create", &arguments.to_string())]));
        let asked = scene.laptop.asked("remind me").await;
        asked.respond(reply("I will."));
        scene.laptop.until(main.id, is_idle).await;
        if set_out_of_contact {
            tokio::time::sleep(LAPTOP_GONE).await;
            mend(&scene.mesh, &scene.second.node, &scene.laptop.node);
        } else {
            followed(&scene.first.node, &scene.laptop.node).await;
        }
        followed(&scene.second.node, &scene.laptop.node).await;
        scene.close();
        tokio::time::sleep(Duration::from_mins(4)).await;
        assert_eq!(holder(&scene.first, main.id).await, id(&scene.laptop));
        let sides = [&mut scene.first, &mut scene.second];
        let (there, given) = asked_at(sides, "look into the oven").await;
        given.respond(reply("The oven!"));
        there.until(main.id, is_idle).await;
        let log = there.log(main.id).await;
        let reminders = inputs(&log).filter_map(|event| match &event.body {
            EventBody::Reminder { due_at, .. } => Some((*due_at, event.received_at)),
            _ => None,
        });
        let [(due_at, given_at)] = reminders.collect::<Vec<_>>()[..] else {
            panic!("the reminder is given once");
        };
        assert_eq!(due_at, due);
        assert!(given_at - due < chrono::Duration::seconds(5));
        scene.stop().await;
    }
}

/// The laptop goes on by itself for a while once it lost contact, and reaches one of the others
/// again when its time is up, though not the one that decides. What it had begun goes on there.
#[tokio::test(start_paused = true)]
async fn work_that_reaches_another_node_once_its_own_is_gone_goes_on_there() {
    let mut scene = scene().await;
    let main = scene.laptop.open("main").await;
    for side in [&scene.first, &scene.second] {
        side.node.follows(&scene.laptop.node).await;
    }
    scene.close();
    scene.laptop.say(main.id, "write the report").await;
    let _writing = scene.laptop.asked("write the report").await;
    tokio::time::sleep(LAPTOP_GONE).await;
    mend(&scene.mesh, &scene.second.node, &scene.laptop.node);
    let goes_on = scene.second.asked("write the report").await;
    goes_on.respond(reply("Here it is."));
    scene.second.until(main.id, is_idle).await;
    scene.stop().await;
}

/// The laptop is gone just as a node that is to go on with what it did is held up over another
/// tree, in which something changes as well. Which of the two that node turns to first is left to
/// chance, so this comes about several times; the laptop's work goes on each time.
#[tokio::test(start_paused = true)]
async fn work_goes_on_though_its_node_is_gone_as_another_tree_changes() {
    const TIMES: usize = 8;
    let mut scene = scene().await;
    assert!(declare_often_offline(&scene.second).await);
    let mut others = Vec::new();
    for time in 0..TIMES {
        others.push(scene.second.open(&format!("notes-{time}")).await);
    }
    for side in [&scene.first, &scene.laptop] {
        side.node.follows(&scene.second.node).await;
    }
    // From now on it is connected with the others and answers nothing.
    let silent = id(&scene.second);
    scene.second.node.stop().await;
    let _link = scene.mesh.link(silent);
    tokio::time::sleep(LAPTOP_GONE).await;
    let (first, laptop) = (&mut scene.first, &mut scene.laptop);
    for (time, other) in others.iter().enumerate() {
        let (root, task) = (format!("work-{time}"), format!("write report {time}"));
        let work = laptop.open(&root).await;
        laptop.say(work.id, &task).await;
        let _writing = laptop.asked(&task).await;
        followed(&first.node, &laptop.node).await;
        first.say(other.id, "are you there").await;
        tokio::time::sleep(Duration::from_secs(1)).await;
        part(&scene.mesh, &first.node, &laptop.node);
        tokio::time::sleep(LAPTOP_GONE).await;
        first.say(other.id, "never mind").await;
        first.node.kernel.archive(&other.name).await.unwrap();
        assert!(!first.is_asked());
        scene
            .mesh
            .part(id(first), silent, Apart::Dialing { failed: None });
        first.asked(&task).await.respond(reply("Here it is."));
        first.until(work.id, is_idle).await;
        scene.mesh.mend(id(first), silent);
        mend(&scene.mesh, &first.node, &laptop.node);
        tokio::time::sleep(LAPTOP_GONE).await;
    }
    stop([scene.laptop, scene.first]).await;
}

/// The owner speaks on their laptop to a Session of a node that has been away for long: the laptop
/// goes on with it at once.
#[tokio::test(start_paused = true)]
async fn a_session_whose_node_is_gone_goes_on_where_it_is_spoken_to() {
    let mut scene = scene().await;
    let notes = scene.second.open("notes").await;
    scene.laptop.node.follows(&scene.second.node).await;
    for side in [&scene.first, &scene.laptop] {
        part(&scene.mesh, &side.node, &scene.second.node);
    }
    // While it may still be back in time, the words only wait.
    tokio::time::sleep(LAPTOP_GONE).await;
    scene.laptop.say(notes.id, "are you there").await;
    tokio::time::sleep(Duration::from_secs(30)).await;
    assert!(!scene.laptop.is_asked());
    let absence = scene
        .laptop
        .node
        .kernel
        .holder_absence(&notes)
        .await
        .unwrap()
        .unwrap();
    assert!(!absence.holder.gone && absence.obstacle.is_none());
    tokio::time::sleep(GONE).await;
    let asked = scene.laptop.asked("are you there").await;
    asked.respond(reply("here"));
    scene.laptop.until(notes.id, is_idle).await;
    assert_eq!(inputs(&scene.laptop.log(notes.id).await).count(), 1);
    assert_eq!(holder(&scene.laptop, notes.id).await, id(&scene.laptop));
    scene.stop().await;
}

/// A node that is meant to be there loses contact. `main` hears it there, may go on for a while,
/// and then stands still; what it had under way is not lost. Another node tells it again and goes
/// on.
#[tokio::test(start_paused = true)]
async fn main_hears_that_its_node_lost_contact_and_then_goes_on_elsewhere() {
    let mut scene = scene().await;
    let main = scene.second.open("main").await;
    scene.second.say(main.id, "watch the servers").await;
    let asked = scene.second.asked("watch the servers").await;
    asked.respond(reply("I do."));
    scene.second.until(main.id, is_idle).await;
    for side in [&scene.first, &scene.laptop] {
        followed(&side.node, &scene.second.node).await;
    }
    for side in [&scene.first, &scene.laptop] {
        part(&scene.mesh, &side.node, &scene.second.node);
    }
    tokio::time::sleep(Duration::from_secs(40)).await;
    let told = scene.second.asked("I do.").await;
    told.respond(reply("I will look."));
    scene.second.until(main.id, is_idle).await;
    tokio::time::sleep(GONE).await;
    let before = scene.second.log(main.id).await;
    scene.second.say(main.id, "still there?").await;
    tokio::time::sleep(Duration::from_secs(10)).await;
    assert!(!scene.second.is_asked());
    assert_eq!(scene.second.log(main.id).await, before);

    let sides = [&mut scene.first, &mut scene.laptop];
    let (there, told) = asked_at(sides, "watch the servers").await;
    told.respond(reply("I will find out."));
    there.until(main.id, is_idle).await;
    // It is told once, though two nodes tell it.
    let second: NodeName = "second".parse().unwrap();
    let log = there.log(main.id).await;
    let [
        (
            node,
            ContactChange::Gone {
                only_votes: false, ..
            },
        ),
    ] = contacts(&log)[..]
    else {
        panic!("{:?}", contacts(&log));
    };
    assert_eq!(node, &second);
    let [(node, ContactChange::Lost { .. })] = contacts(&before)[..] else {
        panic!("{:?}", contacts(&before));
    };
    assert_eq!(node, &second);
    scene.stop().await;
}

/// A tree is held by a node that another is connected with, though the control plane is not in its
/// reach. The tree cannot come by itself, so it is taken over, by the owner at any time and else
/// once its time is up, and nothing of it is left behind.
#[tokio::test(start_paused = true)]
async fn a_tree_that_cannot_come_by_itself_is_taken_over_from_a_node_that_is_connected() {
    let mut scene = scene().await;
    let [main, notes] = [
        scene.laptop.open("main").await,
        scene.laptop.open("notes").await,
    ];
    scene.second.node.follows(&scene.laptop.node).await;
    part(&scene.mesh, &scene.first.node, &scene.laptop.node);
    tokio::time::sleep(Duration::from_secs(15)).await;
    scene.second.take_over("notes").await;
    assert_eq!(holder(&scene.second, notes.id).await, id(&scene.second));

    scene.laptop.say(main.id, "work on it").await;
    let asked = scene.laptop.asked("work on it").await;
    asked.respond(calls(vec![send("docs", "write it down")]));
    let _waiting = scene.laptop.asked("work on it").await;
    // The holder takes what is said to it here, and can do nothing with it.
    scene.second.say(main.id, "and send it").await;
    let sides = [&mut scene.second, &mut scene.first];
    let (there, _prompt) = asked_at(sides, "and send it").await;
    assert_eq!(id(there), holder(there, main.id).await);
    let log = there.log(main.id).await;
    assert!(log.starts_with(&scene.laptop.log(main.id).await));
    scene.stop().await;
}

/// The laptop is connected with the node that holds `main`, and is itself out of contact with the
/// rest. `main` stays where it can go on, and goes to the laptop once that is back.
#[tokio::test(start_paused = true)]
async fn a_tree_does_not_go_to_a_node_that_is_out_of_contact() {
    let mut scene = scene().await;
    let main = scene.second.open("main").await;
    scene.laptop.node.follows(&scene.second.node).await;
    part(&scene.mesh, &scene.first.node, &scene.laptop.node);
    let laptop = id(&scene.laptop);
    let mut contact = scene.second.node.store.contact();
    let absent = contact.wait_for(|contact| contact.absence_of(laptop).is_some());
    absent.await.unwrap();
    scene.second.roam(main.id, "laptop").await;
    let failed = |body: &EntryBody| matches!(body, EntryBody::RoamFailed { .. });
    let failed = scene.second.until_logged(main.id, failed).await;
    let out_of_contact = RoamFailure::from(RoamObstacle::OutOfContact);
    assert!(matches!(
        failed.body,
        EntryBody::RoamFailed { failure, .. } if failure == out_of_contact
    ));
    scene.second.say(main.id, "go there").await;
    let asked = scene.second.asked("go there").await;
    asked.respond(calls(vec![go("laptop")]));
    scene
        .second
        .asked("go there")
        .await
        .respond(reply("Then I stay."));
    scene.second.until(main.id, is_idle).await;
    let said =
        "You cannot go to `laptop` now: it is itself out of contact with the rest of your Space.";
    let log = scene.second.log(main.id).await;
    let told = log.iter().find_map(|entry| match &entry.body {
        EntryBody::ToolCallSettled { result, .. } => Some(&result.content),
        _ => None,
    });
    assert!(told.unwrap().ends_with(said), "{told:?}");

    mend(&scene.mesh, &scene.first.node, &scene.laptop.node);
    let back = contact.wait_for(|contact| contact.absence_of(laptop).is_none());
    back.await.unwrap();
    scene.second.roam(main.id, "laptop").await;
    scene.laptop.until(main.id, is_idle).await;
    scene.stop().await;
}

/// No one is there to go on with what the laptop does, so it waits where it is: the call that ran
/// as its time ran out has its result written once contact is back, and its Run goes on.
#[tokio::test(start_paused = true)]
async fn what_no_one_goes_on_with_waits_where_it_is_and_goes_on_once_contact_is_back() {
    let (mesh, first, mut second) = two_nodes().await;
    // Neither may go on with it: nothing is said, and the other cannot use the model.
    let mut document = configuration();
    document["endpoint"]["reply"]["nodes"] = serde_json::json!(["second"]);
    configure(&first, &second, &document).await;
    let main = second.open("main").await;
    let notes = second.open("notes").await;
    second.say(main.id, "write it").await;
    let writing = second.asked("write it").await;
    followed(&first.node, &second.node).await;
    part(&mesh, &first.node, &second.node);
    tokio::time::sleep(GONE).await;
    writing.respond(calls(vec![call("schedule_list", "{}")]));
    second.say(main.id, "and send it").await;
    tokio::time::sleep(GONE).await;
    let before = second.log(main.id).await;
    assert!(!second.is_asked());

    // The owner need not wait for a halt that no one can take now.
    let halted = second.node.kernel.halt(notes.id).await.unwrap();
    let halted = stopped_here(halted);
    assert!(halted.lost_contact.is_some());
    assert_eq!(halted.halt_pending, [notes.reference()]);
    assert_eq!(second.log(main.id).await, before);

    // The one that could not go on says why.
    let page = first.node.status().await;
    let kinds = page.attention().into_iter().map(|item| item.kind);
    let away: Vec<_> = kinds
        .filter_map(|kind| match kind {
            AttentionKind::NodeAbsent { node, .. } => Some(node.to_string()),
            AttentionKind::CannotGoOn { root, holder, .. } => Some(format!("{root} on {holder}")),
            _ => None,
        })
        .collect();
    assert_eq!(away, ["main on second", "second"]);

    mend(&mesh, &first.node, &second.node);
    let settled = |body: &EntryBody| matches!(body, EntryBody::ToolCallSettled { .. });
    second.until_logged(main.id, settled).await;
    let goes_on = second.asked("and send it").await;
    goes_on.respond(reply("sent"));
    second.until(main.id, is_idle).await;
    let halted = |body: &EntryBody| {
        let input = body.consumed();
        input.is_some_and(|input| matches!(input.body, EventBody::Halt(_)))
    };
    second.until_logged(notes.id, halted).await;
    let log = second.log(main.id).await;
    assert!(log.starts_with(&before));
    assert_eq!(left_absent(&log), None);
    stop([first, second]).await;
}

/// A call runs on the laptop as contact is lost. Where the tree goes on, it is not known what came
/// of the call, and it is not run again; back on the laptop, its result is written nowhere.
#[tokio::test(start_paused = true)]
async fn what_came_of_a_call_that_ran_on_a_node_that_is_gone_is_not_known_elsewhere() {
    let mut scene = scene().await;
    let main = scene.laptop.open("main").await;
    scene.laptop.say(main.id, "deploy it").await;
    let asked = scene.laptop.asked("deploy it").await;
    let deploys = serde_json::json!({"command": "sleep 600", "timeout_ms": 600_000});
    asked.respond(calls(vec![call("shell_exec", &deploys.to_string())]));
    let started = |body: &EntryBody| matches!(body, EntryBody::ToolCallStarted { .. });
    scene.laptop.until_logged(main.id, started).await;
    for side in [&scene.first, &scene.second] {
        followed(&side.node, &scene.laptop.node).await;
    }
    scene.close();
    let sides = [&mut scene.first, &mut scene.second];
    let (there, prompt) = asked_at(sides, "deploy it").await;
    prompt.respond(reply("I will look whether it is there."));
    there.until(main.id, is_idle).await;
    let log = there.log(main.id).await;
    let mut settled = log.iter().filter_map(|entry| match &entry.body {
        EntryBody::ToolCallSettled { result, .. } => Some(&result.outcome),
        _ => None,
    });
    assert!(matches!(settled.next(), Some(Settlement::Unknown { .. })));
    assert!(settled.next().is_none());
    scene.open();
    let same = || async { scene.laptop.log(main.id).await == log };
    while !same().await {
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    scene.stop().await;
}

/// A node is removed. What it held goes on elsewhere once the time that it was promised is up, and
/// at once when it had been away for that long already.
#[tokio::test(start_paused = true)]
async fn what_a_removed_node_held_goes_on_elsewhere() {
    let mut scene = scene().await;
    let [main, notes] = [
        scene.laptop.open("main").await,
        scene.second.open("notes").await,
    ];
    for side in [&scene.first, &scene.second] {
        side.node.follows(&scene.second.node).await;
        side.node.follows(&scene.laptop.node).await;
    }
    scene.close();
    tokio::time::sleep(LAPTOP_GONE).await;
    let laptop = "laptop".parse().unwrap();
    scene.first.node.membership.remove(&laptop).await.unwrap();
    scene.first.say(main.id, "are you there").await;
    let asked = scene.first.asked("are you there").await;
    asked.respond(reply("here"));

    let second = "second".parse().unwrap();
    scene.first.node.membership.remove(&second).await.unwrap();
    scene.first.say(notes.id, "and you").await;
    let waiting = scene
        .first
        .node
        .kernel
        .holder_absence(&notes)
        .await
        .unwrap()
        .unwrap();
    assert!(!waiting.holder.gone);
    tokio::time::sleep(LAPTOP_GONE).await;
    assert!(!scene.first.is_asked());
    tokio::time::sleep(GONE).await;
    let asked = scene.first.asked("and you").await;
    asked.respond(reply("here"));
    assert_eq!(holder(&scene.first, notes.id).await, id(&scene.first));
    scene.stop().await;
}

/// The words for a tree whose node is gone wait where no reply model can answer them, which says
/// so, until the owner takes the tree over at a node that has one.
#[tokio::test(start_paused = true)]
async fn a_node_that_cannot_go_on_with_a_tree_leaves_it_and_says_why() {
    let mut scene = scene().await;
    let mut document = configuration();
    document["endpoint"]["reply"]["nodes"] = serde_json::json!(["laptop", "second"]);
    scene.configure(&document).await;
    let main = scene.laptop.open("main").await;
    for side in [&scene.first, &scene.second] {
        side.node.follows(&scene.laptop.node).await;
    }
    scene.close();
    tokio::time::sleep(LAPTOP_GONE).await;
    scene.first.say(main.id, "are you there").await;
    tokio::time::sleep(LAPTOP_GONE).await;
    assert_eq!(holder(&scene.first, main.id).await, id(&scene.laptop));
    let absence = scene
        .first
        .node
        .kernel
        .holder_absence(&main)
        .await
        .unwrap()
        .unwrap();
    let none = HoldObstacle::NoReplyModel {
        session: main.name.clone(),
        profile: main.profile.clone(),
    };
    assert!(absence.holder.gone);
    assert_eq!(absence.obstacle, Some(none));
    let cannot = "`first` cannot go on with it: none of the reply models of profile `default`, which `main` is set to use, is available there.";
    let told = waits(&scene.first, main.id).await.unwrap();
    let elsewhere = " Take it over on another node with `enco takeover main`.";
    assert!(told.ends_with(&format!("{cannot}{elsewhere}")), "{told}");
    let told = waits_read_by(&scene.first, main.id, None).await.unwrap();
    assert!(told.ends_with(cannot), "{told}");
    let listed = listed(&scene.first).await;
    assert!(listed.contains(cannot), "{listed}");

    scene.second.take_over("main").await;
    let asked = scene.second.asked("are you there").await;
    asked.respond(reply("here"));
    scene.stop().await;
}

/// The owner gave the Session another profile just before its laptop was closed, and of the other
/// nodes the one that cannot use it has not heard. As that one sees something to do, it has the
/// other tell it first, and leaves the tree where it is.
#[tokio::test(start_paused = true)]
async fn a_node_goes_by_all_there_is_of_a_tree_as_it_asks_itself_whether_it_can_go_on() {
    let mut scene = scene().await;
    let mut document = configuration();
    document["endpoint"]["local"] = document["endpoint"]["reply"].clone();
    document["endpoint"]["local"]["nodes"] = serde_json::json!(["laptop", "second"]);
    document["profile"]["local"] =
        serde_json::json!({"reply": ["local"], "compaction": ["compaction"]});
    scene.configure(&document).await;
    let main = scene.laptop.open("main").await;
    for side in [&scene.first, &scene.second] {
        side.node.follows(&scene.laptop.node).await;
    }
    part(&scene.mesh, &scene.first.node, &scene.laptop.node);
    let local: ProfileName = "local".parse().unwrap();
    let kernel = &scene.laptop.node.kernel;
    kernel.set_profile(main.id, &local).await.unwrap();
    followed(&scene.second.node, &scene.laptop.node).await;
    scene.close();
    tokio::time::sleep(LAPTOP_GONE).await;
    scene.first.say(main.id, "are you there").await;
    tokio::time::sleep(LAPTOP_GONE).await;
    assert_eq!(holder(&scene.first, main.id).await, id(&scene.laptop));
    let absence = scene.first.node.kernel.holder_absence(&main).await;
    let none = HoldObstacle::NoReplyModel {
        session: main.name.clone(),
        profile: local,
    };
    assert_eq!(absence.unwrap().unwrap().obstacle, Some(none));

    scene.second.take_over("main").await;
    let asked = scene.second.asked("are you there").await;
    asked.respond(reply("here"));
    scene.stop().await;
}

/// Of a node that loses contact again and again, `main` hears there that contact is lost, and that
/// it is back once that has held; nothing in between, and nothing on the other side.
#[tokio::test(start_paused = true)]
async fn a_connection_that_comes_and_goes_is_told_of_once() {
    let mut scene = scene().await;
    let main = scene.second.open("main").await;
    let parted = [&scene.first, &scene.laptop];
    let apart = |lost: bool| {
        for side in parted {
            let change = if lost { part } else { mend };
            change(&scene.mesh, &side.node, &scene.second.node);
        }
    };
    apart(true);
    for _ in 0..2 {
        tokio::time::sleep(Duration::from_secs(40)).await;
        apart(false);
        tokio::time::sleep(Duration::from_mins(1)).await;
        apart(true);
    }
    apart(false);
    tokio::time::sleep(Duration::from_mins(7)).await;
    answer(&mut scene.second).await;
    let log = scene.second.log(main.id).await;
    let [(_, ContactChange::Lost { .. }), (_, ContactChange::Back)] = contacts(&log)[..] else {
        panic!("{:?}", contacts(&log));
    };
    scene.stop().await;
}

/// `main` was told that a node is gone, so it hears that the node is back: though the owner
/// declared meanwhile that it is often offline, and though `main` runs without their context.
#[tokio::test(start_paused = true)]
async fn main_hears_that_a_node_is_back_once_it_was_told_that_it_is_gone() {
    for owner_context in [true, false] {
        let (mesh, mut first, second) = two_nodes().await;
        let mut document = configuration();
        document["profile"]["other"] = serde_json::json!({
            "reply": ["reply"], "compaction": ["compaction"], "tools": [],
            "owner_context": owner_context, "requires_lifeline": false,
        });
        configure(&first, &second, &document).await;
        let main = first.open("main").await;
        let other = "other".parse().unwrap();
        first
            .node
            .kernel
            .set_profile(main.id, &other)
            .await
            .unwrap();
        part(&mesh, &first.node, &second.node);
        tokio::time::sleep(GONE).await;
        answer(&mut first).await;
        mend(&mesh, &first.node, &second.node);
        assert!(declare_often_offline(&second).await);
        tokio::time::sleep(Duration::from_mins(7)).await;
        answer(&mut first).await;
        let log = first.log(main.id).await;
        let [(_, ContactChange::Gone { .. }), (_, ContactChange::Back)] = contacts(&log)[..] else {
            panic!("{:?}", contacts(&log));
        };
        stop([first, second]).await;
    }
}

/// Enco stops on a node before it knows how what it declared of itself was decided. Out of contact,
/// the node goes on for the shorter of the two times, and says that it does.
#[tokio::test(start_paused = true)]
async fn a_node_that_does_not_know_its_own_term_goes_by_the_shorter_and_says_so() {
    let (mesh, first, mut second) = two_nodes().await;
    let main = second.open("main").await;
    part(&mesh, &first.node, &second.node);
    let _database = refuse(&second, "DELETE ON meta");
    assert!(!declare_often_offline(&second).await);
    tokio::time::sleep(LAPTOP_GONE).await;
    let lost = lost(&second);
    assert!(lost.trees_wait);
    assert_eq!((lost.until - lost.since).num_seconds(), 28);
    second.say(main.id, "are you there").await;
    tokio::time::sleep(LAPTOP_GONE).await;
    assert!(!second.is_asked());
    stop([first, second]).await;
}

/// What a node declares of itself is decided, and it does not hear so. Another goes by that, so
/// the node does as well, whatever it declares after that and finds no one for. Once contact is
/// back, it declares itself anew and goes by that.
#[tokio::test(start_paused = true)]
async fn a_node_goes_by_what_may_have_been_decided_of_it_though_it_declares_again() {
    let (mesh, mut first, mut second) = two_nodes().await;
    let main = second.open("main").await;
    second.say(main.id, "write the report").await;
    let writing = second.asked("write the report").await;
    followed(&first.node, &second.node).await;
    let often_offline = Declaration {
        uptime: Some(Uptime::OftenOffline),
        ..Declaration::default()
    };
    declare_unheard(&mesh, &first, &second, often_offline).await;
    let addresses = Declaration {
        addresses: Some(Addresses::default()),
        ..Declaration::default()
    };
    assert!(!declare(&second, addresses).await);
    for uptime in [Uptime::OftenOffline, Uptime::AlwaysOn] {
        assert!(!declare_uptime(&second, uptime).await);
        tokio::time::sleep(Duration::from_secs(5)).await;
        assert!(lost(&second).trees_wait);
    }
    let goes_on = first.asked("write the report").await;
    writing.respond(calls(vec![call("schedule_list", "{}")]));
    tokio::time::sleep(LAPTOP_GONE).await;
    assert!(!second.is_asked());
    goes_on.respond(reply("Here it is."));
    first.until(main.id, is_idle).await;

    mend(&mesh, &first.node, &second.node);
    assert!(declare_uptime(&second, Uptime::AlwaysOn).await);
    tokio::time::sleep(LAPTOP_GONE).await;
    part(&mesh, &first.node, &second.node);
    tokio::time::sleep(LAPTOP_GONE).await;
    let lost = lost(&second);
    assert_eq!((lost.until - lost.since).num_minutes(), 15);
    stop([first, second]).await;
}

/// What a node declares of itself is refused, all of it, and it does not hear so. It reads that once
/// contact is back, and goes by what stands.
#[tokio::test(start_paused = true)]
async fn a_node_goes_by_what_was_decided_of_it_once_it_reads_that() {
    let (mesh, first, second) = two_nodes().await;
    let relay = Declaration {
        relay: RelayChange::Run("https://relay.example:4433".parse().unwrap()),
        ..Declaration::default()
    };
    assert!(declare(&first, relay.clone()).await);
    let taken = Declaration {
        uptime: Some(Uptime::OftenOffline),
        ..relay
    };
    declare_unheard(&mesh, &first, &second, taken).await;
    tokio::time::sleep(LAPTOP_GONE).await;
    assert!(lost(&second).trees_wait);

    mend(&mesh, &first.node, &second.node);
    second.node.follows(&first.node).await;
    tokio::time::sleep(LAPTOP_GONE).await;
    part(&mesh, &first.node, &second.node);
    tokio::time::sleep(LAPTOP_GONE).await;
    let lost = lost(&second);
    assert!(!lost.trees_wait);
    assert_eq!((lost.until - lost.since).num_minutes(), 15);
    stop([first, second]).await;
}

/// The owner has a root go elsewhere, whose node is gone. Whoever has the request goes on with the
/// tree, and carries the request out.
#[tokio::test(start_paused = true)]
async fn a_root_whose_node_is_gone_goes_where_it_is_asked_to() {
    let scene = scene().await;
    let main = scene.laptop.open("main").await;
    for side in [&scene.first, &scene.second] {
        side.node.follows(&scene.laptop.node).await;
    }
    scene.close();
    tokio::time::sleep(LAPTOP_GONE).await;
    scene.first.roam(main.id, "second").await;
    let there = async {
        while holder(&scene.first, main.id).await != id(&scene.second) {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    tokio::time::timeout(PATIENCE, there).await.unwrap();
    scene.stop().await;
}

/// Enco stops at the node that goes on with the tree before anything is written there. After the
/// restart the tree goes on as it would have, with one input that says that its work was cut off.
#[tokio::test(start_paused = true)]
async fn a_tree_that_was_taken_over_goes_on_once_though_enco_restarts() {
    let (mesh, first, mut second) = two_nodes().await;
    assert!(declare_often_offline(&second).await);
    let main = second.open("main").await;
    second.say(main.id, "write the report").await;
    let _writing = second.asked("write the report").await;
    followed(&first.node, &second.node).await;
    let refused = refuse(&first, "INSERT ON log");
    part(&mesh, &first.node, &second.node);
    tokio::time::sleep(LAPTOP_GONE).await;
    let stopped = |state: &ActorState| matches!(state, ActorState::Stopped { .. });
    first.until(main.id, stopped).await;
    let nodes = [id(&first), id(&second)];
    let mut first = first
        .restart(&mesh, || {
            allow(&refused);
            apart(&mesh, nodes);
        })
        .await;
    let asked = first.asked("write the report").await;
    asked.respond(reply("Here it is."));
    first.until(main.id, is_idle).await;
    let log = first.log(main.id).await;
    let on = second.node.store.node();
    let told: Vec<_> = inputs(&log).skip(1).map(|event| &event.body).collect();
    assert_eq!(told, [&EventBody::WorkCutOff { on }]);
    let arrivals = log
        .iter()
        .filter(|entry| entry.body.taken_over_at().is_some());
    assert_eq!(arrivals.count(), 1);
    stop([first, second]).await;
}

/// What whoever says something to a Session is told while it waits, at each node as that one can
/// tell: a node that is itself out of contact says nothing of the others.
#[tokio::test(start_paused = true)]
async fn whoever_says_something_is_told_why_it_waits_and_until_when() {
    let scene = scene().await;
    let notes = scene.second.open("notes").await;
    let main = scene.laptop.open("main").await;
    for side in [&scene.first, &scene.laptop] {
        side.node.follows(&scene.second.node).await;
        side.node.follows(&scene.laptop.node).await;
    }
    for side in [&scene.first, &scene.laptop] {
        part(&scene.mesh, &side.node, &scene.second.node);
    }
    tokio::time::sleep(LAPTOP_GONE).await;
    let still = "`notes` is on `second`, which is out of contact. This waits here. If `second` is not back by ";
    let then = ", `notes` goes on here, on `laptop`, by itself.";
    for (owner, now) in [
        (
            Some(OwnerAt::CommandLine),
            " To have it go on here now, run `enco takeover notes`.",
        ),
        (
            Some(OwnerAt::PrivateConversation),
            " To have it go on here now, send `/takeover notes`.",
        ),
        // In a group chat no one can.
        (None, ""),
    ] {
        let told = waits_read_by(&scene.laptop, notes.id, owner).await.unwrap();
        assert!(told.starts_with(still), "{told}");
        assert!(told.ends_with(&format!("{then}{now}")), "{told}");
    }
    let shown = listed(&scene.laptop).await;
    let lines: Vec<_> = shown.lines().collect();
    let [those, "", second_is, notes_there, "", how] = lines[..] else {
        panic!("{shown}")
    };
    assert_eq!(those, "These Sessions are on nodes that are out of reach.");
    let since = "On `second`, out of contact since ";
    assert!(second_is.starts_with(since), "{shown}");
    let by_itself = " on, each goes on by itself at a node that can take it, once there is something to do in it:";
    assert!(second_is.ends_with(by_itself), "{shown}");
    assert_eq!(notes_there, "- `notes`: nothing of it is here yet.");
    let now = "To have one go on here, on `laptop`, run `enco takeover <name>`. ";
    assert!(how.starts_with(now), "{shown}");

    part(&scene.mesh, &scene.first.node, &scene.laptop.node);
    tokio::time::sleep(LAPTOP_GONE).await;
    let lost = "This node has been out of contact with the rest of the Space since ";
    let missing = "This node is not connected with `first`. This waits ";
    for (session, on, until) in [
        (
            notes.id,
            "`notes` is on `second`. ",
            "here and goes to `second` once contact is back.",
        ),
        (main.id, "`main` is on `laptop`. ", "until contact is back."),
    ] {
        let told = waits(&scene.laptop, session).await.unwrap();
        assert!(told.starts_with(&format!("{on}{lost}")), "{told}");
        assert!(told.ends_with(&format!("{missing}{until}")), "{told}");
    }
    // The one node that votes is among those it misses, so it can take nothing over either.
    let shown = listed(&scene.laptop).await;
    let notes_there = "\n\nOn `second`, not connected:\n- `notes`: nothing of it is here yet.\n";
    assert!(shown.contains(notes_there), "{shown}");
    let none_now = "\n\nFor now none of them can go on here, on `laptop`, because the control plane is out of reach: this node is not connected with `first`.";
    assert!(shown.ends_with(none_now), "{shown}");
    // Its time is up, so nothing that is said to it here waits.
    assert_eq!(waits(&scene.first, main.id).await, None);
    scene.stop().await;
}

/// The owner archives a root whose node is gone in the middle of its work. No node takes it over
/// for that, nor asks for it again and again.
#[tokio::test(start_paused = true)]
async fn an_archived_tree_stays_with_a_node_that_is_gone() {
    let mut scene = scene().await;
    let main = scene.laptop.open("main").await;
    scene.laptop.say(main.id, "write the report").await;
    let _writing = scene.laptop.asked("write the report").await;
    for side in [&scene.first, &scene.second] {
        followed(&side.node, &scene.laptop.node).await;
    }
    scene.close();
    scene.first.node.kernel.archive("main").await.unwrap();
    tokio::time::sleep(LAPTOP_GONE).await;
    let decided = || *scene.first.node.store.applied().borrow();
    let before = decided();
    tokio::time::sleep(Duration::from_mins(1)).await;
    assert_eq!(decided(), before);
    assert_eq!(holder(&scene.first, main.id).await, id(&scene.laptop));
    scene.stop().await;
}
