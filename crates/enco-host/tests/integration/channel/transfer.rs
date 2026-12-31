//! A channel account goes from node to node: the one that serves it is away, back, starts again,
//! cannot serve it or is no longer listed, while the owner goes on writing. Three nodes over a mesh
//! share one service, in the time of the test.
use super::{
    service::{Bot, Service},
    *,
};
use crate::support::{
    allow,
    sides::{Prompts, Side, asked_at, provider, refuse, send},
    space::{self, apply, mend, part, write_configuration},
};
use enco_host::channel::ChannelSupervisor;
use tempfile::TempDir;

/// Longer than an account stays with a node that is away.
const GONE: Duration = Duration::from_secs(45);

/// A node with its channels.
struct Host {
    side: Side,
    channels: ChannelSupervisor,
}

/// The first node alone votes, and has `main`. The other two are listed for the account.
struct Scene {
    mesh: Mesh,
    service: Service,
    first: Host,
    second: Host,
    third: Host,
}

/// What code a node named `name` runs, and what its models are asked.
fn code(name: &'static str, service: &Service) -> (Arc<ScriptedRuntime>, [Prompts; 2]) {
    let (asking, prompts) = provider();
    let mut loaded = fixture(asking, ScriptedProvider::new(vec![]));
    loaded.channel = Some(Arc::new(Bot {
        node: name,
        service: service.clone(),
    }));
    (factory_runtime(loaded), prompts)
}

impl Host {
    fn new(node: space::Node, prompts: [Prompts; 2]) -> Self {
        Self::serving(Side::new(node, prompts))
    }

    /// Start the channels of a node that runs.
    fn serving(side: Side) -> Self {
        let node = &side.node;
        let channels = ChannelSupervisor::start(
            channel_deps(&node.kernel, &node.store, &node.background),
            node.vault.as_ref(),
        );
        Self { side, channels }
    }

    /// Start the node of `home`, which is called `name`.
    async fn start(mesh: &Mesh, home: TempDir, name: &'static str, service: &Service) -> Self {
        let (runtime, prompts) = code(name, service);
        Self::new(space::start_with(mesh, home, runtime).await, prompts)
    }

    /// Stop its channels, and start them anew.
    async fn reopen(&mut self) {
        self.channels.shutdown().await.unwrap();
        let node = &self.side.node;
        self.channels = ChannelSupervisor::start(
            channel_deps(&node.kernel, &node.store, &node.background),
            node.vault.as_ref(),
        );
    }

    async fn stop(self) -> TempDir {
        self.channels.shutdown().await.unwrap();
        let home = self.side.node.stop().await;
        drop(self.channels);
        home
    }

    /// How the only account stands here.
    async fn state(&self) -> ChannelState {
        let mut statuses = self.channels.status().await.unwrap();
        assert_eq!(statuses.len(), 1);
        statuses.remove(0).state
    }

    /// What came of the deliveries of the only account that failed for good, as this node has it.
    async fn failures(&self) -> Vec<Settlement> {
        let mut statuses = self.channels.status().await.unwrap();
        let failures = statuses.remove(0).recent_failures.into_iter();
        failures.map(|failure| failure.settlement.outcome).collect()
    }

    /// What `session` heard of the owner, by its history here.
    async fn heard(&self, session: SessionId) -> Vec<String> {
        let events = consumed(&self.side.node.kernel, session).await.into_iter();
        let texts = events.filter_map(|event| match event.body {
            EventBody::UserMessage { text, .. } => Some(text),
            _ => None,
        });
        texts.collect()
    }

    /// Whether this node has accepted, or copied that another did, the owner's message `at` that
    /// place.
    async fn has(&self, at: usize) -> bool {
        let account = ChannelAccount::new("service", "bot");
        let (store, update) = (&self.side.node.store, at.to_string());
        let seen = store.connection_update_seen(&account, &update);
        seen.await.unwrap()
    }

    /// Wait until it has that.
    async fn until_has(&self, at: usize) {
        let has = async {
            while !self.has(at).await {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        };
        tokio::time::timeout(GONE, has).await.unwrap();
    }
}

/// The configuration that lists `nodes` for the account.
fn listing(nodes: &[&str]) -> Value {
    let mut document = configuration();
    document["channel"]["service"] = account_on(nodes);
    document
}

fn account_on(nodes: &[&str]) -> Value {
    json!({
        "plugin": "fixture", "base_url": "https://service.invalid", "owner": "owner",
        "nodes": nodes,
    })
}

impl Scene {
    /// The nodes run with `document`; the first of the account's nodes serves it.
    async fn new(document: &Value) -> Self {
        let (mesh, service) = (Mesh::default(), Service::default());
        let (runtime, prompts) = code("first", &service);
        let first = Host::new(space::founded_with(&mesh, runtime).await, prompts);
        let [mut second, mut third] = [None, None];
        for (name, host) in [("second", &mut second), ("third", &mut third)] {
            let home = tempfile::tempdir().unwrap();
            space::join(&mesh, &first.side.node, home.path(), name).await;
            *host = Some(Host::start(&mesh, home, name, &service).await);
        }
        let scene = Self {
            mesh,
            service,
            first,
            second: second.unwrap(),
            third: third.unwrap(),
        };
        scene.first.side.open("main").await;
        scene.configure(document).await;
        scene
    }

    /// The same, with the second and the third node listed. The owner has talked in `main`, and the
    /// first node has `other` as well.
    async fn with_another_session() -> Self {
        let mut scene = Self::new(&listing(&["second", "third"])).await;
        scene.exchange("hello", "one").await;
        scene.first.side.open("other").await;
        for host in [&scene.second, &scene.third] {
            host.side.node.follows(&scene.first.side.node).await;
        }
        scene.others_know().await;
        scene
    }

    async fn configure(&self, document: &Value) {
        let first = &self.first.side.node;
        write_configuration(first, document);
        apply(first).await;
        for host in [&self.second, &self.third] {
            space::caught_up(&host.side.node, first).await;
        }
    }

    /// The owner writes `text`, `main` or another Session on the first node answers `answer`, and
    /// the owner is shown it.
    async fn exchange(&mut self, text: &str, answer: &str) {
        self.service.write(text);
        self.first.side.asked(text).await.respond(reply(answer));
        self.service.until_shown(answer).await;
    }

    /// The second node serves the account, and the owner writes in the Session `other`. The third
    /// waits to hear what `other` did with that, until it finds that it cannot copy it. The owner
    /// goes on in `main`; what they were shown by then. The third hears of the account from the
    /// second alone.
    async fn write_past_a_stopped_copy(&mut self) -> Vec<String> {
        self.exchange("hello", "one").await;
        let other = self.first.side.open("other").await;
        for host in [&self.second, &self.third] {
            host.side.node.follows(&self.first.side.node).await;
        }
        self.others_know().await;
        drop(refuse(&self.first.side, "INSERT ON connection_commits"));
        let of_other = format!("INSERT ON tree_commits WHEN NEW.root = '{}'", other.id);
        drop(refuse(&self.third.side, &of_other));
        let [first, third] = [&self.first, &self.third].map(|host| &host.side.node);
        part(&self.mesh, first, third);
        self.service.select("other");
        for (text, answer) in [("are you there", "two"), ("and now", "three")] {
            self.exchange(text, answer).await;
            self.others_know().await;
        }
        assert!(!self.third.has(3).await);
        let [first, third] = [&self.first, &self.third].map(|host| &host.side.node);
        mend(&self.mesh, first, third);
        self.service.select("main");
        self.service.until_shown("Switched to `main`.").await;
        self.exchange("welcome back", "four").await;
        self.others_know().await;
        self.service.shown()
    }

    /// The second node loses contact with the others, and the owner writes more than a node is told
    /// at once. The third hears a part of what the second did, from the second alone, and goes on
    /// with the account once that one is gone. What the owner wrote.
    async fn go_on_with_a_part(&mut self) -> Vec<String> {
        self.lose_second();
        let before = self.service.written();
        let long = "x".repeat(400_000);
        let written = (1..=5).map(|number| format!("message {number} {long}"));
        let written: Vec<_> = written.collect();
        written.iter().for_each(|text| self.service.write(text));
        self.second.until_has(before + 4).await;
        let fourth = before + 3;
        let refused = format!("INSERT ON connection_commits WHEN NEW.update_key = '{fourth}'");
        let refused = refuse(&self.third.side, &refused);
        let [second, third] = [&self.second, &self.third].map(|host| &host.side.node);
        mend(&self.mesh, second, third);
        self.third.until_has(before + 2).await;
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(!self.third.has(fourth).await);
        part(&self.mesh, second, third);
        allow(&refused);
        tokio::time::sleep(GONE).await;
        assert!(matches!(self.third.state().await, ChannelState::Running));
        written
    }

    /// `main` gives the child `docs` something to do, and the owner sends the conversation there.
    /// The third node cannot copy the tree from before that on, until this is allowed.
    async fn talk_to_a_child(&mut self) -> rusqlite::Connection {
        self.exchange("hello", "one").await;
        let main = self.first.side.open("main").await;
        self.others_know().await;
        let of_main = format!("INSERT ON tree_commits WHEN NEW.root = '{}'", main.id);
        let refused = refuse(&self.third.side, &of_main);
        self.service.write("get help");
        let first = &mut self.first.side;
        let asked = first.asked("get help").await;
        asked.respond(calls(vec![send("docs", "look it up")]));
        first.asked("get help").await.respond(reply("two"));
        first.asked("look it up").await.respond(reply("found it"));
        first.asked("found it").await.respond(reply("three"));
        self.service.until_shown("three").await;
        self.service.select("main/docs");
        refused
    }

    /// Have neither the first nor the third node copy what the second does with the account from the
    /// message `number` on, until that is allowed.
    fn lose_commits_from(&self, number: usize) -> [rusqlite::Connection; 2] {
        let accepts = format!("INSERT ON connection_commits WHEN NEW.update_key = '{number}'");
        [&self.first, &self.third].map(|host| refuse(&host.side, &accepts))
    }

    /// Wait until every node has each Session as the others have it.
    async fn until_alike(&self) {
        let alike = async {
            let [first, second, third] = [&self.first, &self.second, &self.third];
            let known = async |host: &Host| space::known(&host.side.node).await;
            while known(first).await != known(second).await
                || known(first).await != known(third).await
            {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        };
        tokio::time::timeout(GONE, alike).await.unwrap();
    }

    /// Let some time pass, in which every node hears what the one that serves the account did.
    async fn others_know(&self) {
        tokio::time::sleep(Duration::from_secs(1)).await;
    }

    /// Have the second node lose contact with the others.
    fn lose_second(&self) {
        let second = &self.second.side.node;
        part(&self.mesh, &self.first.side.node, second);
        part(&self.mesh, &self.third.side.node, second);
    }

    fn second_is_back(&self) {
        let second = &self.second.side.node;
        mend(&self.mesh, &self.first.side.node, second);
        mend(&self.mesh, &self.third.side.node, second);
    }

    async fn stop(self) {
        for host in [self.third, self.second, self.first] {
            host.stop().await;
        }
    }
}

/// The node that serves the account is away, and the one listed after it goes on: the conversation
/// still goes where the owner sent it, and nothing is answered twice. Once the first is back for
/// good, it has the account again.
#[tokio::test(start_paused = true)]
async fn an_account_goes_on_while_its_node_is_away_and_comes_back() {
    let mut scene = Scene::new(&listing(&["second", "third"])).await;
    scene.exchange("hello", "one").await;
    let other = scene.first.side.open("other").await;
    scene.second.side.node.follows(&scene.first.side.node).await;
    scene.service.select("other");
    scene.service.until_shown("Switched to `other`.").await;
    assert_eq!(scene.service.speakers(), ["second"]);

    scene.others_know().await;
    scene.lose_second();
    tokio::time::sleep(GONE).await;
    scene.exchange("anyone there", "two").await;
    assert_eq!(scene.service.speakers(), ["second", "third"]);
    let heard = consumed(&scene.first.side.node.kernel, other.id).await;
    assert_eq!(heard.len(), 1);

    scene.second_is_back();
    tokio::time::sleep(Duration::from_mins(4)).await;
    scene.exchange("and now", "three").await;
    assert_eq!(scene.service.speakers(), ["second", "third"]);
    assert!(matches!(
        scene.second.state().await,
        ChannelState::Standby { holder: Some(holder), .. } if holder.as_str() == "third"
    ));
    scene.service.until_speaks("second").await;
    scene.exchange("welcome back", "four").await;
    assert_eq!(scene.service.speakers(), ["second", "third", "second"]);
    let answers = ["one", "Switched to `other`.", "two", "three", "four"];
    assert_eq!(scene.service.shown(), answers);
    scene.stop().await;
}

/// A Session whose node is gone goes on with its work at another by itself. The conversation says
/// nothing of the break, and the Agent still owes an answer to what the owner asked before it.
#[tokio::test(start_paused = true)]
async fn work_that_goes_on_elsewhere_still_owes_its_answer() {
    let mut scene = Scene::new(&listing(&["second", "third"])).await;
    scene.second.side.open("work").await;
    scene.service.select("work");
    scene.service.until_shown("Switched to `work`.").await;
    scene.service.write("write the report");
    let _writing = scene.second.side.asked("write the report").await;
    scene.others_know().await;
    scene.lose_second();
    // Longer than a node that is meant to be there may be away.
    tokio::time::sleep(Duration::from_mins(16)).await;

    let sides = [&mut scene.first.side, &mut scene.third.side];
    let (there, asked) = asked_at(sides, "write the report").await;
    // Silence is refused, so the Agent goes on in the same Run.
    asked.respond(crate::silence::skip("nothing to say"));
    let refused = there.asked("nothing to say").await;
    refused.respond(reply("Here it is."));
    scene.service.until_shown("Here it is.").await;
    let shown = ["Switched to `work`.", "Here it is."];
    assert_eq!(scene.service.shown(), shown);
    scene.stop().await;
}

/// A group that the owner opened to everyone stays open whichever node serves the account: a member
/// who is not the owner is answered there, in the Session that the group has had from the start.
#[tokio::test(start_paused = true)]
async fn a_group_stays_open_as_its_account_changes_nodes() {
    let mut document = listing(&["second", "third"]);
    document["profile"]["group"] = json!({
        "reply": ["reply"], "compaction": ["compaction"], "tools": [],
        "owner_context": false, "requires_lifeline": false,
    });
    document["channel"]["service"]["group_profile"] = json!("group");
    let mut scene = Scene::new(&document).await;
    let opened = "Everyone in this group can now ask the Agent.";
    scene.service.open_to_everyone("group");
    scene.service.until_shown(opened).await;
    let mut shown = vec![opened.to_owned()];
    for (round, nodes) in [
        ["second", "third"],
        ["third", "second"],
        ["second", "third"],
    ]
    .iter()
    .enumerate()
    {
        if round > 0 {
            document["channel"]["service"]["nodes"] = json!(nodes);
            scene.configure(&document).await;
        }
        scene.service.until_speaks(nodes[0]).await;
        let (question, answer) = (format!("question {round}"), format!("answer {round}"));
        scene.service.ask_in("group", &question);
        // The group's Session is where the first node to serve the account created it.
        let asked = scene.second.side.asked(&question).await;
        asked.respond(reply(&answer));
        scene.service.until_shown(&answer).await;
        assert_eq!(scene.service.speakers().last(), Some(&nodes[0]));
        shown.push(answer);
    }
    assert_eq!(scene.service.shown(), shown);
    scene.until_alike().await;
    // `main` and the group's.
    assert_eq!(space::known(&scene.first.side.node).await.len(), 2);
    scene.stop().await;
}

/// The owner puts another node first while they write and answers of several parts are on their
/// way. Each part of each is shown once, in order, whichever node does it.
#[tokio::test(start_paused = true)]
async fn nothing_is_lost_or_repeated_as_an_account_changes_nodes() {
    let mut scene = Scene::new(&listing(&["second", "third"])).await;
    scene.service.be_slow();
    let answer = |number: usize| {
        let parts = ["begins", "goes on", "ends"];
        parts.map(|part| format!("answer {number} {part}"))
    };
    let mut expected = Vec::new();
    for number in 0..12 {
        scene.service.write(&format!("question {number}"));
        if number == 4 {
            scene.configure(&listing(&["third", "second"])).await;
        }
        let asked = scene.first.side.asked(&format!("question {number}")).await;
        asked.respond(reply(&answer(number).join("\n")));
        expected.extend(answer(number));
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
    scene.service.until_shown(expected.last().unwrap()).await;
    assert_eq!(scene.service.shown(), expected);
    assert_eq!(scene.service.speakers(), ["second", "third"]);
    scene.stop().await;
}

/// A node that the owner takes off the list lets go at once, though the one that is left is away.
/// That one goes on as soon as it is there.
#[tokio::test(start_paused = true)]
async fn a_node_that_is_no_longer_listed_lets_go() {
    let mut scene = Scene::new(&listing(&["second"])).await;
    scene.exchange("hello", "one").await;
    let [first, second, third] = [&scene.first, &scene.second, &scene.third];
    let [first, second, third] = [first, second, third].map(|host| &host.side.node);
    part(&scene.mesh, first, third);
    part(&scene.mesh, second, third);
    write_configuration(first, &listing(&["third"]));
    apply(first).await;
    space::caught_up(second, first).await;
    scene.service.write("anyone there");
    tokio::time::sleep(GONE).await;
    assert!(matches!(
        scene.second.state().await,
        ChannelState::Elsewhere { .. }
    ));
    assert!(scene.service.keeps_anything());

    mend(&scene.mesh, first, third);
    mend(&scene.mesh, second, third);
    let asked = scene.first.side.asked("anyone there").await;
    asked.respond(reply("two"));
    scene.service.until_shown("two").await;
    assert_eq!(scene.service.speakers(), ["second", "third"]);
    scene.stop().await;
}

/// A node lets go of the account having done more than any other has a copy of. The next waits
/// while the first may still tell it the rest: it would say again what the owner was shown.
#[tokio::test(start_paused = true)]
async fn a_node_waits_for_the_rest_of_what_the_last_one_did() {
    let mut scene = Scene::new(&listing(&["second"])).await;
    scene.exchange("hello", "one").await;
    scene.others_know().await;
    let _refused = refuse(&scene.first.side, "INSERT ON connection_commits");
    let [second, third] = [&scene.second, &scene.third].map(|host| &host.side.node);
    part(&scene.mesh, second, third);
    scene.exchange("how are you", "two").await;
    scene.configure(&listing(&["third"])).await;
    tokio::time::sleep(Duration::from_mins(5)).await;
    assert!(matches!(
        scene.third.state().await,
        ChannelState::Standby { holder: None, .. }
    ));

    let [second, third] = [&scene.second, &scene.third].map(|host| &host.side.node);
    mend(&scene.mesh, second, third);
    scene.exchange("and now", "three").await;
    assert_eq!(scene.service.speakers(), ["second", "third"]);
    assert_eq!(scene.service.shown(), ["one", "two", "three"]);
    scene.stop().await;
}

/// The second node is taken off the list, and is there the whole time. The third cannot copy all
/// that the second did, so it does not wait for that: it goes on from what it has, and shows an
/// answer again.
#[tokio::test(start_paused = true)]
async fn a_node_whose_copy_stopped_goes_on_from_there() {
    let mut scene = Scene::new(&listing(&["second"])).await;
    scene.exchange("hello", "one").await;
    scene.others_know().await;
    let second_hold = "INSERT ON connection_commits WHEN NEW.epoch = 1";
    let _refused = refuse(&scene.third.side, second_hold);
    scene.exchange("how are you", "two").await;
    scene.others_know().await;
    scene.configure(&listing(&["third"])).await;
    scene.exchange("and now", "three").await;
    assert_eq!(scene.service.speakers(), ["second", "third"]);
    assert_eq!(scene.service.shown(), ["one", "two", "two", "three"]);
    scene.stop().await;
}

/// The second node is gone when the third has copied a part of what it did. The third reads on from
/// before that part: the service gives it the messages it lacks, and `main` hears each one once. An
/// answer in the part, of which no one knows whether it arrived, is not shown again.
#[tokio::test(start_paused = true)]
async fn a_node_with_a_part_of_what_was_accepted_passes_over_nothing() {
    let mut scene = Scene::new(&listing(&["second", "third"])).await;
    scene.exchange("hello", "one").await;
    let main = scene.first.side.open("main").await;
    scene.others_know().await;
    // The third is told of the rest by no one else.
    let _refused = refuse(&scene.first.side, "INSERT ON connection_commits");
    let [second, third] = [&scene.second, &scene.third].map(|host| &host.side.node);
    part(&scene.mesh, second, third);
    scene.service.go_unheard(true);
    scene.exchange("how are you", "two").await;
    scene.service.until_all_read().await;
    scene.service.go_unheard(false);
    let written = scene.go_on_with_a_part().await;
    while scene.first.heard(main.id).await.len() < 7 {
        scene.first.side.asked("").await.respond(reply("noted"));
    }
    scene.service.until_shown("noted").await;
    assert_eq!(scene.service.speakers(), ["second", "third"]);
    let mut shown = scene.service.shown();
    // The second told the owner where the messages waited.
    shown.retain(|text| !text.contains("is not connected now"));
    assert_eq!(shown[..3], ["one", "two", "noted"]);
    let failures = scene.third.failures().await;
    assert!(matches!(failures[..], [Settlement::Unknown { .. }]));
    // What the second hands over once it is back is known by then.
    scene.second_is_back();
    tokio::time::sleep(Duration::from_mins(1)).await;
    let mut expected = ["hello", "how are you"].map(str::to_owned).to_vec();
    expected.extend(written);
    assert_eq!(scene.first.heard(main.id).await, expected);
    scene.stop().await;
}

/// In the part that the third has are two questions to a Session that the account never went to
/// before: one that the Session has taken, and one that still waits, from a conversation that the
/// owner wrote in for the first time. Each answer comes where it was asked, though the third starts
/// its channels again before. It says whose it is, for the conversations go to `main` there.
#[tokio::test(start_paused = true)]
async fn what_was_asked_in_a_part_is_answered() {
    let mut scene = Scene::with_another_session().await;
    // The third is told of the rest by the second alone.
    let _refused = refuse(&scene.first.side, "INSERT ON connection_commits");
    let [second, third] = [&scene.second, &scene.third].map(|host| &host.side.node);
    part(&scene.mesh, second, third);
    scene.service.select("other");
    scene.service.write("how far is it");
    let taken = scene.first.side.asked("how far is it").await;
    scene.service.select("main");
    scene.exchange("and now", "two").await;
    scene.service.until_all_read().await;
    scene.lose_second();
    scene.service.select_in("elsewhere", "other");
    scene.service.write_in("elsewhere", "and by train");
    scene.go_on_with_a_part().await;
    scene.third.reopen().await;

    taken.respond(reply("three"));
    scene.service.until_shown("three").await;
    let waited = scene.first.side.asked("and by train").await;
    waited.respond(reply("four"));
    scene.service.until_shown("four").await;
    let mut shown = scene.service.shown();
    // The second told the owner where the messages waited.
    shown.retain(|text| !text.contains("is not connected now") && !text.starts_with("Switched"));
    let [three, four] = ["three", "four"].map(|answer| ["[other]", "", answer]);
    assert_eq!(shown, [&["one", "two"][..], &three, &four].concat());
    assert!(scene.third.failures().await.is_empty());
    scene.stop().await;
}

/// The owner sends the conversation to another Session and asks something there, and the second node
/// is gone before the others could copy either. The Session answers while no node serves the
/// account. The third shows the answer. It reads the question again and gives it to no one, for a
/// Session has it. The conversation goes on where the third knows it to go.
#[tokio::test(start_paused = true)]
async fn an_answer_that_came_meanwhile_is_shown() {
    let mut scene = Scene::with_another_session().await;
    let refused = scene.lose_commits_from(1);
    scene.service.select("other");
    scene.service.until_all_read().await;
    scene.service.write("how far is it");
    let asked = scene.first.side.asked("how far is it").await;
    scene.lose_second();
    refused.iter().for_each(allow);
    asked.respond(reply("two"));
    scene.service.until_shown("two").await;
    scene.service.until_all_read().await;
    assert!(scene.first.has(2).await);
    assert!(!scene.first.side.is_asked());
    scene.exchange("and by train", "three").await;
    for (session, heard) in [
        ("main", ["hello", "and by train"].as_slice()),
        ("other", &["how far is it"]),
    ] {
        let session = scene.first.side.open(session).await;
        assert_eq!(scene.first.heard(session.id).await, heard);
    }
    let shown = ["one", "Switched to `other`.", "[other]", "", "two", "three"];
    assert_eq!(scene.service.shown(), shown);
    assert_eq!(scene.service.speakers(), ["second", "third"]);
    scene.stop().await;
}

/// The owner sends the conversation to `other`, which is on the second node. That one is gone before
/// the others could copy it, and `other` takes a message meanwhile. The third reads that again and
/// gives it to `main`, which is busy. Both Sessions have it then, and both answer: the others go on
/// copying each, `main` takes it once it is free, and the third shows what `other` says though it
/// never sent anything there. The owner can go back to the message where the conversation goes.
#[tokio::test(start_paused = true)]
async fn a_message_that_two_sessions_were_given_is_answered_by_both() {
    let mut scene = Scene::new(&listing(&["second", "third"])).await;
    scene.exchange("hello", "one").await;
    let main = scene.first.side.open("main").await;
    let other = scene.second.side.open("other").await;
    for host in [&scene.first, &scene.third] {
        host.side.node.follows(&scene.second.side.node).await;
    }
    scene.others_know().await;
    let refused = scene.lose_commits_from(1);
    scene.service.select("other");
    scene.service.until_all_read().await;
    scene.first.side.say(main.id, "take your time").await;
    let busy = scene.first.side.asked("take your time").await;
    scene.lose_second();
    refused.iter().for_each(allow);
    scene.service.write("how far is it");
    let late = scene.second.side.asked("how far is it").await;
    tokio::time::sleep(GONE).await;
    assert!(scene.third.has(2).await);

    scene.second_is_back();
    scene.until_alike().await;
    assert_eq!(scene.third.heard(other.id).await, ["how far is it"]);
    late.respond(reply("two"));
    scene.service.until_shown("two").await;
    busy.respond(reply("done"));
    let asked = scene.first.side.asked("how far is it").await;
    asked.respond(reply("three"));
    scene.service.until_shown("three").await;

    scene.service.select("other");
    scene.service.go_back_to(2);
    let again = scene.second.side.asked("how far is it").await;
    again.respond(reply("four"));
    scene.service.until_shown("four").await;
    scene.until_alike().await;
    scene.stop().await;
}

/// The owner has the second node take `work` over from the third, which is out of reach. The second
/// is gone before the first could copy that it did, and the first reads the same message again. The
/// owner agreed to end what the third held and no more, so `work` stays with the second, which may
/// still go on with it. Asked anew, the first takes it over.
#[tokio::test(start_paused = true)]
async fn a_takeover_that_another_node_reads_again_is_not_done_again() {
    let mut scene = Scene::new(&listing(&["second", "first"])).await;
    scene.exchange("hello", "one").await;
    let work = scene.third.side.open("work").await;
    for host in [&scene.first, &scene.second] {
        host.side.node.follows(&scene.third.side.node).await;
    }
    scene.others_know().await;
    let [first, second, third] = [&scene.first, &scene.second, &scene.third];
    for host in [first, second] {
        part(&scene.mesh, &host.side.node, &third.side.node);
    }
    let refused = refuse(&first.side, "INSERT ON connection_commits");
    let holder = async || {
        let there = first.side.node.store.elsewhere(work.id).await.unwrap();
        there.map(|elsewhere| elsewhere.holder.name.to_string())
    };
    scene.service.take_over("work");
    while holder().await.as_deref() != Some("second") {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    scene.lose_second();
    allow(&refused);
    assert!(scene.service.keeps_anything());

    let not_again = "`work` is on `second` now: that came first";
    scene.service.until_shown(not_again).await;
    assert!(first.has(1).await);
    assert_eq!(scene.service.speakers(), ["second", "first"]);
    assert_eq!(holder().await.as_deref(), Some("second"));

    scene.service.take_over("work");
    while holder().await.is_some() {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    scene.stop().await;
}

/// The node that serves the account is out of contact with its Space, and still reaches the
/// service. What the owner writes then stays with the service, so the node that goes on has it too.
#[tokio::test(start_paused = true)]
async fn what_a_node_reads_while_it_is_out_of_contact_stays_with_the_service() {
    let mut scene = Scene::new(&listing(&["second", "third"])).await;
    scene.exchange("hello", "one").await;
    scene.others_know().await;
    scene.lose_second();
    scene.service.write("is it done");
    tokio::time::sleep(Duration::from_secs(15)).await;
    assert!(scene.second.has(1).await);
    assert!(scene.service.keeps_anything());
    let asked = scene.first.side.asked("is it done").await;
    asked.respond(reply("two"));
    scene.service.until_shown("two").await;

    // Back in contact, the second hands over what it read, which is known by then.
    scene.second_is_back();
    tokio::time::sleep(Duration::from_mins(1)).await;
    assert!(!scene.first.side.is_asked());
    let mut shown = scene.service.shown();
    // The second told the owner where the message waited.
    shown.retain(|text| !text.contains("is not connected now"));
    assert_eq!(shown, ["one", "two"]);
    scene.stop().await;
}

/// While it is out of contact for long, the only node listed for an account sends nothing. The
/// connection waits, and goes on as contact is back.
#[tokio::test(start_paused = true)]
async fn a_node_that_is_out_of_contact_sends_nothing_until_it_is_back() {
    let mut scene = Scene::new(&listing(&["second"])).await;
    scene.exchange("hello", "one").await;
    scene.lose_second();
    tokio::time::sleep(Duration::from_secs(29)).await;
    let sent = scene.service.requests();
    scene.service.write("anyone there");
    tokio::time::sleep(Duration::from_mins(10)).await;
    assert_eq!(scene.service.requests(), sent);
    assert!(matches!(scene.second.state().await, ChannelState::Running));

    scene.second_is_back();
    let asked = scene.first.side.asked("anyone there").await;
    asked.respond(reply("two"));
    scene.service.until_shown("two").await;
    assert_eq!(scene.service.shown(), ["one", "two"]);
    scene.stop().await;
}

/// The third node does not hear from the first, which has `main`. It does not take from the second
/// that a message was accepted before it has what became of the message.
#[tokio::test(start_paused = true)]
async fn a_copy_has_a_message_before_it_has_that_it_was_accepted() {
    let mut scene = Scene::new(&listing(&["second"])).await;
    scene.exchange("hello", "one").await;
    let main = scene.first.side.open("main").await;
    let [first, second, third] = [&scene.first, &scene.second, &scene.third];
    let [first, second, third] = [first, second, third].map(|host| &host.side.node);
    space::followed(third, first).await;
    part(&scene.mesh, first, third);
    part(&scene.mesh, second, third);
    // By the time the third hears of this from the second, `main` has taken it.
    scene.exchange("how are you", "two").await;
    let [second, third] = [&scene.second, &scene.third].map(|host| &host.side.node);
    mend(&scene.mesh, second, third);
    tokio::time::sleep(Duration::from_secs(20)).await;
    assert!(!scene.third.has(1).await);
    let [first, third] = [&scene.first, &scene.third].map(|host| &host.side.node);
    mend(&scene.mesh, first, third);
    scene.third.until_has(1).await;
    let heard = consumed(&scene.third.side.node.kernel, main.id).await;
    assert_eq!(heard.len(), 2);
    scene.stop().await;
}

/// A node that the service does not answer lets go of the account for one that it does, and has it
/// again once it is answered.
#[tokio::test(start_paused = true)]
async fn an_account_goes_to_a_node_that_the_service_answers() {
    let mut scene = Scene::new(&listing(&["second", "third"])).await;
    scene.exchange("hello", "one").await;
    scene.service.answer("second", false);
    scene.service.write("anyone there");
    let asked = scene.first.side.asked("anyone there").await;
    asked.respond(reply("two"));
    scene.service.until_shown("two").await;
    assert!(matches!(
        scene.second.state().await,
        ChannelState::Opening { retrying: Some(_) }
    ));
    scene.service.answer("second", true);
    scene.service.until_speaks("second").await;
    scene.exchange("and now", "three").await;
    assert_eq!(scene.service.speakers(), ["second", "third", "second"]);
    assert_eq!(scene.service.shown(), ["one", "two", "three"]);
    scene.stop().await;
}

/// The service tells the second node which account it has, and gives it nothing to read. The node
/// lets another go on and does not take the account back at once, for it would read no more than
/// before. After a while it tries again.
#[tokio::test(start_paused = true)]
async fn a_node_that_can_read_nothing_lets_another_go_on() {
    let mut scene = Scene::new(&listing(&["second", "third"])).await;
    scene.exchange("hello", "one").await;
    scene.service.bar("second", true);
    scene.service.write("anyone there");
    tokio::time::sleep(Duration::from_mins(3)).await;
    let asked = scene.first.side.asked("anyone there").await;
    asked.respond(reply("two"));
    scene.service.until_shown("two").await;
    tokio::time::sleep(Duration::from_mins(45)).await;
    scene.exchange("and now", "three").await;
    assert_eq!(scene.service.speakers(), ["second", "third"]);
    assert!(matches!(
        scene.second.state().await,
        ChannelState::Standby { holder: Some(holder), others_first: Some(_), .. }
            if holder.as_str() == "third"
    ));

    scene.service.bar("second", false);
    scene.service.until_speaks("second").await;
    scene.exchange("welcome back", "four").await;
    assert_eq!(scene.service.speakers(), ["second", "third", "second"]);
    assert_eq!(scene.service.shown(), ["one", "two", "three", "four"]);
    scene.stop().await;
}

/// The second node is away, having done more than any other heard of. The third takes the account,
/// can read nothing, and lets go of it without having done anything. The second has the account
/// again: it waits for nothing from the third, which has less.
#[tokio::test(start_paused = true)]
async fn an_account_comes_back_from_a_node_that_did_nothing_with_it() {
    let mut scene = Scene::new(&listing(&["second", "third"])).await;
    scene.exchange("hello", "one").await;
    scene.others_know().await;
    scene.service.bar("third", true);
    scene.lose_second();
    // The second read on once more meanwhile, and the third did not hear of it.
    tokio::time::sleep(GONE).await;
    assert!(matches!(scene.third.state().await, ChannelState::Running));

    scene.second_is_back();
    tokio::time::sleep(Duration::from_mins(10)).await;
    assert!(matches!(scene.second.state().await, ChannelState::Running));
    scene.exchange("still there", "two").await;
    assert_eq!(scene.service.speakers(), ["second"]);
    assert_eq!(scene.service.shown(), ["one", "two"]);
    scene.stop().await;
}

/// The copy that the third node has of a conversation stopped, and the second, which has it all,
/// lets go of the account and stays. The third goes on with the account all the same.
#[tokio::test(start_paused = true)]
async fn an_account_is_taken_though_the_copy_of_a_conversation_stopped() {
    let mut scene = Scene::new(&listing(&["second"])).await;
    let mut shown = scene.write_past_a_stopped_copy().await;
    scene.configure(&listing(&["third"])).await;
    scene.exchange("still there", "five").await;
    shown.push("five".into());
    assert_eq!(scene.service.shown(), shown);
    assert_eq!(scene.service.speakers(), ["second", "third"]);
    scene.stop().await;
}

/// The same, but the second node is gone at once. The third heard of all it did with the account,
/// in the other conversations too, and shows nothing again.
#[tokio::test(start_paused = true)]
async fn nothing_is_shown_again_though_the_copy_of_a_conversation_stopped() {
    let mut scene = Scene::new(&listing(&["second", "third"])).await;
    let mut shown = scene.write_past_a_stopped_copy().await;
    scene.lose_second();
    tokio::time::sleep(GONE).await;
    scene.exchange("still there", "five").await;
    shown.push("five".into());
    assert_eq!(scene.service.shown(), shown);
    assert_eq!(scene.service.speakers(), ["second", "third"]);
    scene.stop().await;
}

/// The copy that the third node has of `main` stopped before that had a child, with which the owner
/// went on. The third goes on with the account and lets go of the child, which it knows nothing of.
/// Once it starts again it copies the child too, and shows nothing again of what that one said.
#[tokio::test(start_paused = true)]
async fn nothing_is_shown_again_once_a_child_is_there_too() {
    let mut scene = Scene::new(&listing(&["second", "third"])).await;
    let refused = scene.talk_to_a_child().await;
    scene.exchange("thanks", "four").await;
    scene.others_know().await;
    let mut shown = scene.service.shown();
    scene.lose_second();
    tokio::time::sleep(GONE).await;
    assert!(matches!(scene.third.state().await, ChannelState::Running));

    allow(&refused);
    let home = scene.third.stop().await;
    scene.third = Host::start(&scene.mesh, home, "third", &scene.service).await;
    scene.third.side.node.follows(&scene.first.side.node).await;
    scene.exchange("one more thing", "five").await;
    shown.push("five".into());
    assert_eq!(scene.service.shown(), shown);
    assert_eq!(scene.service.speakers(), ["second", "third"]);
    scene.stop().await;
}

/// The same, but the child has yet to answer the owner when the third node lets go of it, and is
/// archived once it did. The third shows the answer when it goes on with all of that.
#[tokio::test(start_paused = true)]
async fn what_a_child_said_is_shown_once_it_is_there_though_it_is_archived() {
    let mut scene = Scene::new(&listing(&["second", "third"])).await;
    let refused = scene.talk_to_a_child().await;
    scene.service.write("thanks");
    let asked = scene.first.side.asked("thanks").await;
    scene.others_know().await;
    scene.lose_second();
    tokio::time::sleep(GONE).await;
    assert!(matches!(scene.third.state().await, ChannelState::Running));

    let docs = scene.first.side.open("main/docs").await;
    let kernel = &scene.first.side.node.kernel;
    let mut entries = kernel.subscribe(docs.id).await.unwrap();
    asked.respond(reply("four"));
    finish(&mut entries).await;
    kernel.archive("main/docs").await.unwrap();
    allow(&refused);
    let home = scene.third.stop().await;
    let (runtime, prompts) = code("third", &scene.service);
    let third = space::start_with(&scene.mesh, home, runtime).await;
    let third = Side::new(third, prompts);
    third.until_logged(docs.id, EntryBody::ends_log).await;
    scene.third = Host::serving(third);
    scene.service.until_shown("four").await;
    scene.stop().await;
}

/// The second node, out of contact, archives a child with a question of the owner's still waiting,
/// and the connection there is done with the child. The first takes the tree over from before that:
/// the child answers, and is archived again. The second has all of this before it goes on with the
/// account, and shows the answer.
#[tokio::test(start_paused = true)]
async fn what_a_child_said_after_a_takeover_is_shown_though_it_had_ended_before() {
    let mut scene = Scene::new(&listing(&["second"])).await;
    let second = &mut scene.second.side;
    second.open("work").await;
    scene.service.select("work");
    scene.service.write("get help");
    let asked = second.asked("get help").await;
    asked.respond(calls(vec![send("docs", "look it up")]));
    second.asked("get help").await.respond(reply("one"));
    let _busy = second.asked("look it up").await;
    let docs = second.open("work/docs").await;
    scene.service.until_shown("one").await;
    scene.service.select("work/docs");
    scene.service.write("how far is it");
    scene.service.until_all_read().await;
    scene.until_alike().await;

    scene.lose_second();
    let node = &scene.second.side.node;
    node.kernel.archive("work/docs").await.unwrap();
    let account = ChannelAccount::new("service", "bot");
    let let_go = async {
        let followed = async || {
            let state = node.store.connection_state(&account).await.unwrap();
            state.unwrap()["followed"]
                .get(docs.id.to_string())
                .is_some()
        };
        while followed().await {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    };
    tokio::time::timeout(GONE, let_go).await.unwrap();
    scene.second.channels.shutdown().await.unwrap();

    let first = &mut scene.first.side;
    first.take_over("work").await;
    let asked = first.asked("how far is it").await;
    let kernel = &first.node.kernel;
    let mut entries = kernel.subscribe(docs.id).await.unwrap();
    asked.respond(reply("two"));
    finish(&mut entries).await;
    kernel.archive("work/docs").await.unwrap();

    scene.second_is_back();
    scene.until_alike().await;
    scene.second.reopen().await;
    scene.service.until_shown("two").await;
    scene.stop().await;
}

/// The third node is asked to let go of the account just as it loses contact with the node that
/// votes. It stops, and cannot have it recorded. The second, which asked, goes on once the third is
/// gone, though the two are connected.
#[tokio::test(start_paused = true)]
async fn an_account_goes_on_when_letting_go_is_not_recorded() {
    let mut scene = Scene::new(&listing(&["third"])).await;
    scene.exchange("hello", "one").await;
    scene.service.answer("second", false);
    scene.configure(&listing(&["second", "third"])).await;
    scene.others_know().await;
    let [first, third] = [&scene.first, &scene.third].map(|host| &host.side.node);
    part(&scene.mesh, first, third);
    scene.service.answer("second", true);
    scene.second.reopen().await;
    tokio::time::sleep(GONE).await;
    assert!(matches!(
        scene.third.state().await,
        ChannelState::Stopped { .. }
    ));
    scene.exchange("anyone there", "two").await;
    assert_eq!(scene.service.speakers(), ["third", "second"]);
    assert_eq!(scene.service.shown(), ["one", "two"]);
    scene.stop().await;
}

/// A node starts again and goes on with the account it had, which no other takes meanwhile. One
/// that finds that it cannot serve the account any more lets go of it.
#[tokio::test(start_paused = true)]
async fn a_node_that_starts_again_goes_on_with_its_account_or_lets_go() {
    let mut scene = Scene::new(&listing(&["second", "third"])).await;
    scene.exchange("hello", "one").await;
    let home = scene.second.stop().await;
    scene.second = Host::start(&scene.mesh, home, "second", &scene.service).await;
    scene.exchange("still there", "two").await;
    assert_eq!(scene.service.speakers(), ["second"]);

    let home = scene.second.stop().await;
    scene.service.answer("second", false);
    scene.second = Host::start(&scene.mesh, home, "second", &scene.service).await;
    tokio::time::sleep(Duration::from_mins(3)).await;
    scene.exchange("and now", "three").await;
    assert_eq!(scene.service.speakers(), ["second", "third"]);
    scene.stop().await;
}

/// Two entries on different nodes reach one account. One node serves it, and the other says which;
/// neither takes it from the other.
#[tokio::test(start_paused = true)]
async fn one_node_serves_an_account_that_two_entries_name() {
    let mut document = listing(&["second"]);
    document["channel"]["again"] = account_on(&["third"]);
    let mut scene = Scene::new(&document).await;
    scene.exchange("hello", "one").await;
    tokio::time::sleep(Duration::from_mins(10)).await;
    scene.exchange("still there", "two").await;
    let speakers = scene.service.speakers();
    assert_eq!(speakers.len(), 1);
    let (serves, other) = match speakers[0] {
        "second" => (&scene.second, &scene.third),
        _ => (&scene.third, &scene.second),
    };
    let states = async |host: &Host| {
        let statuses = host.channels.status().await.unwrap().into_iter();
        let states = statuses.map(|status| status.state);
        states.collect::<Vec<_>>()
    };
    assert!(
        states(serves)
            .await
            .iter()
            .any(|state| matches!(state, ChannelState::Running))
    );
    assert!(states(other).await.iter().any(|state| matches!(
        state,
        ChannelState::Standby { holder: Some(holder), .. } if holder.as_str() == speakers[0]
    )));
    scene.stop().await;
}

/// The third node serves the account while the second works in the Session the conversation goes to.
/// The owner stops that work from the conversation. While the second is out of contact no one here
/// knows what it does, so nothing shows that it is working, and the owner who wants to stop it is
/// told how to go on without it. It shows again as contact is back.
#[tokio::test(start_paused = true)]
async fn work_on_another_node_is_stopped_from_here_and_shown_while_it_is_in_sight() {
    let mut scene = Scene::new(&listing(&["third"])).await;
    let work = scene.second.side.open("work").await;
    scene.third.side.node.follows(&scene.second.side.node).await;
    scene.service.select("work");
    scene.service.until_shown("Switched to `work`.").await;
    scene.service.write("look into it");
    let _looking = scene.second.side.asked("look into it").await;
    scene.service.cancel();
    scene.service.until_shown("Cancellation requested.").await;
    let ended = |body: &EntryBody| matches!(body, EntryBody::RunEnded { end, .. } if *end == RunEnd::Cancelled);
    scene.second.side.until_logged(work.id, ended).await;

    scene.service.write("take your time");
    let busy = scene.second.side.asked("take your time").await;
    let signs = scene.service.signs();
    tokio::time::sleep(Duration::from_secs(10)).await;
    assert!(scene.service.signs() > signs);
    scene.lose_second();
    tokio::time::sleep(GONE).await;
    let signs = scene.service.signs();
    scene.service.cancel();
    let goes_on = "`work` is on `second`, which is out of contact, so what it does there may go on. To have it go on here now, send `/takeover work`.";
    scene.service.until_shown(goes_on).await;
    tokio::time::sleep(Duration::from_mins(1)).await;
    assert_eq!(scene.service.signs(), signs);

    scene.second_is_back();
    tokio::time::sleep(Duration::from_secs(30)).await;
    assert!(scene.service.signs() > signs);
    busy.respond(reply("done"));
    scene.service.until_shown("done").await;
    scene.stop().await;
}
