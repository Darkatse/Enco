//! A second node joins the founder's Space with a ticket, and Sessions go from one to the other,
//! over real `enco` processes.
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "fixture helpers fail the test by panicking"
)]
use crate::{paths::Paths, protocol, protocol::FullNodeCommand, support};
use enco_core::{Addresses, EventId, Home, MemberKind};
use enco_host::{Entrant, JoinAs, SpaceStore, secrets::ensure_key_pair};
use enco_link::Keys;
use std::{
    io::ErrorKind,
    net::{Ipv4Addr, SocketAddr, TcpStream, UdpSocket},
    path::Path,
    process::{Output, Stdio},
    sync::atomic::{AtomicU16, Ordering},
    time::Duration,
};
use support::*;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use wiremock::{Mock, MockServer, ResponseTemplate, matchers::path};

/// A loopback address for a node to declare, at a UDP port that is free and stays free until
/// the node binds it.
fn free_address() -> SocketAddr {
    let ask = |port| {
        let asks = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let patience = Duration::from_millis(100);
        asks.set_read_timeout(Some(patience)).unwrap();
        asks.connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        asks.send(&[0]).and_then(|_| asks.recv(&mut [0]))
    };
    (Ipv4Addr::LOCALHOST, free_port(ask)).into()
}

/// A TCP port for a relay to listen at, free and staying free until the relay binds it.
fn free_tcp_port() -> u16 {
    free_port(|port| TcpStream::connect((Ipv4Addr::LOCALHOST, port)))
}

/// A port at which nothing listens, for it refuses what `ask` asks of it. It stays free until
/// whoever wants it binds it.
///
/// It is asked and not bound to find out: a process that a test starts at that moment may inherit
/// the socket, and would keep the port for as long as it runs.
///
/// The ports lie below the range the system assigns from, and each is handed out once. So no
/// socket that asks the system for a port, in this process or another, takes one in between.
fn free_port<T>(ask: impl Fn(u16) -> std::io::Result<T>) -> u16 {
    static HANDED_OUT: AtomicU16 = AtomicU16::new(0);
    // Processes that run at once start apart.
    let start = u16::try_from(std::process::id() % 100).unwrap() * 100;
    loop {
        let port = 20_000 + (start + HANDED_OUT.fetch_add(1, Ordering::Relaxed)) % 10_000;
        if ask(port).is_err_and(|error| error.kind() == ErrorKind::ConnectionRefused) {
            return port;
        }
    }
}

/// What the node named `name` brings to a Space, over the key files of the home at `paths` as
/// `enco` lays them out, declaring `addresses`.
fn entrant(paths: &Paths, name: &str, addresses: Addresses) -> Entrant {
    let link = Keys::ensure(&paths.link_keys()).unwrap();
    Entrant {
        name: name.parse().unwrap(),
        kind: MemberKind::full(ensure_key_pair(&paths.secrets_key()).unwrap()),
        identity_key: link.identity_key,
        endpoint: link.endpoint,
        addresses,
    }
}

/// Found the home's Space through the store as `enco init` founds it, with the same key files
/// but declaring `address`, then run `enco init`, which writes the home's configuration.
async fn initialize_with_address(root: &Path, address: SocketAddr) {
    let paths = Paths {
        home: Home::new(root.to_path_buf()).unwrap(),
    };
    let founder = || anyhow::Ok(entrant(&paths, NODE, Addresses::new([address]).unwrap()));
    SpaceStore::found(&paths.store(), founder).await.unwrap();
    initialize(root).await;
}

/// A new home holding `config` as its configuration.
fn home_with_config(config: &str) -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join(".data")).unwrap();
    std::fs::write(root.path().join("config.toml"), config).unwrap();
    root
}

/// The output's stderr as text, for refusal assertions.
fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// The ticket `founder`'s daemon issues, as `enco node invite` prints it.
async fn invite(founder: &Daemon) -> String {
    let invited = founder
        .connect()
        .await
        .request(FullNodeCommand::Invite {})
        .await
        .unwrap();
    invited["ticket"].as_str().unwrap().to_owned()
}

/// Status on `daemon` once it lists `members` members and exactly `members - 1` links, each
/// connected, within a bound.
async fn until_members(daemon: &Daemon, members: usize) -> serde_json::Value {
    tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            let status = daemon.status().await;
            let listed = status["node"]["members"].as_array().unwrap();
            let links = status["node"]["links"].as_object().unwrap();
            let connected = |state: &serde_json::Value| state["kind"] == "connected";
            if listed.len() == members
                && links.len() == members - 1
                && links.values().all(connected)
            {
                return status;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the members were not all listed and connected")
}

/// Wait until the secret `name` stands open on `daemon`'s node.
async fn until_opens(daemon: &Daemon, name: &str) {
    tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            let secrets = daemon
                .connect()
                .await
                .request(FullNodeCommand::Secrets {
                    output: protocol::Output::Json,
                })
                .await
                .unwrap();
            let kept = secrets["kept"].as_array().unwrap();
            let open = kept
                .iter()
                .any(|secret| secret["name"] == name && secret["state"]["kind"] == "open");
            if open {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the secret was not opened");
}

#[tokio::test]
async fn a_node_joins_with_a_ticket_and_serves_the_space() {
    let server = MockServer::start().await;
    let config = Daemon::config(&server, "openai-compatible");
    let first = home_with_config(&config);
    initialize_with_address(first.path(), free_address()).await;
    let mut founder = Daemon::start_home(first).await;
    let ticket = invite(&founder).await;

    // The joining home is an empty directory: `enco join` creates everything in it.
    let second = tempfile::tempdir().unwrap();
    let joined = enco(second.path(), &["join", &ticket, "--name", "second"]).await;
    assert!(joined.status.success(), "{}", stderr(&joined));
    let mut joined = Daemon::serve_home(second).await;

    // Both nodes list two members, and each link to the other is connected.
    until_members(&founder, 2).await;
    until_members(&joined, 2).await;

    // The second node opens the secrets set before its join, and one set after it.
    until_opens(&joined, "ENCO_TEST_API_KEY").await;
    founder.set_secret("ENCO_TEST_AFTER_JOIN", "after").await;
    until_opens(&joined, "ENCO_TEST_AFTER_JOIN").await;

    // A secret the second node sets, the founder comes to open.
    joined.set_secret("ENCO_TEST_FROM_SECOND", "second").await;
    until_opens(&founder, "ENCO_TEST_FROM_SECOND").await;

    async fn send(daemon: &Daemon, session: &str) -> anyhow::Result<serde_json::Value> {
        daemon
            .connect()
            .await
            .request(FullNodeCommand::Send {
                session: session.into(),
                text: "hello".into(),
                files: vec![],
                event_id: EventId::new(),
                subscribe: false,
            })
            .await
    }
    // Each node holds the roots it creates: `main` on the founder, `notes` on the second node.
    send(&founder, "main").await.unwrap();
    send(&joined, "notes").await.unwrap();
    // `main` is on the founder, which gets what is said to it on the second node; nothing is said
    // of nodes while the two are connected.
    let sent = send(&joined, "main").await.unwrap();
    assert!(sent["note"].is_null(), "{sent}");
    until_consumed(&founder, "main", sent["event_id"].as_str().unwrap()).await;
    let home = joined.root.path();
    let relative = enco(home, &["working-dir", "main", "here"]).await;
    assert!(!relative.status.success());
    assert!(stderr(&relative).contains("give an absolute path there"));
    let absolute = enco(home, &["working-dir", "main", "/there"]).await;
    assert!(absolute.status.success(), "{}", stderr(&absolute));

    roams_to_the_second(&founder, &joined).await;

    // The founder's unarchived listing holds the second node's root, naming its holder.
    let listed = founder
        .connect()
        .await
        .request(FullNodeCommand::Sessions { archived: false })
        .await
        .unwrap();
    let notes = listed
        .as_array()
        .unwrap()
        .iter()
        .find(|session| session["name"] == "notes")
        .expect("notes is listed");
    assert_eq!(
        notes["holder"]["name"], "second",
        "with its holder: {notes}"
    );

    // What the second node did in it is read on the founder too, over the link between them.
    until_followed(&founder, &joined, "notes").await;

    // The founder archives it by name; the answer is the member that holds it.
    let archived = founder
        .connect()
        .await
        .request(FullNodeCommand::Archive {
            session: "notes".into(),
        })
        .await
        .unwrap();
    let archived = &archived["archived"];
    assert_eq!(archived["holder"], notes["holder"], "{archived}");

    // The holder follows what it applies: the second node's archived listing comes to hold it.
    tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            let archived = joined
                .connect()
                .await
                .request(FullNodeCommand::Sessions { archived: true })
                .await
                .unwrap();
            if archived
                .as_array()
                .unwrap()
                .iter()
                .any(|session| session["name"] == "notes")
            {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the second node did not archive notes");

    joined.stop().await;
    founder.stop().await;
}

/// Asked on either node, `main` goes to the second, and the command waits until it is there. A chat
/// with it says that it leaves, and where it is from then on.
async fn roams_to_the_second(founder: &Daemon, joined: &Daemon) {
    let [first, second] = [founder, joined].map(|daemon| daemon.root.path());
    let mut chat = tokio::process::Command::new(env!("CARGO_BIN_EXE_enco"))
        .args(["chat", "--session", "main"])
        .env("ENCO_HOME", first)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut told = BufReader::new(chat.stdout.take().unwrap()).lines();
    let mut failures = BufReader::new(chat.stderr.take().unwrap()).lines();
    // No model answers here, and once the chat says so, it follows the Session.
    let input = chat.stdin.as_mut().unwrap();
    input.write_all(b"hello\n").await.unwrap();
    let failed = tokio::time::timeout(Duration::from_secs(60), failures.next_line()).await;
    assert!(failed.unwrap().unwrap().is_some());
    for (node, said) in [
        (second, "`main` is on `second` now."),
        (first, "`main` is already on `second`."),
    ] {
        let roamed = enco(node, &["roam", "main", "second"]).await;
        assert!(roamed.status.success(), "{}", stderr(&roamed));
        assert_eq!(String::from_utf8(roamed.stdout).unwrap().trim(), said);
    }
    let mut lines = Vec::new();
    let arrived = async {
        while lines.last().map(String::as_str) != Some("  (on second from here on)") {
            lines.push(told.next_line().await.unwrap().unwrap());
        }
    };
    tokio::time::timeout(Duration::from_secs(60), arrived)
        .await
        .unwrap();
    assert!(lines.iter().any(|line| line == "  (leaving for second)"));
    let nowhere = enco(first, &["roam", "main", "third"]).await;
    assert!(!nowhere.status.success());
    assert!(stderr(&nowhere).contains("the Space has no node named `third`"));
}

/// Wait until the Log of `session` on `daemon` records that it consumed the input `event`.
async fn until_consumed(daemon: &Daemon, session: &str, event: &str) {
    let consumed = async {
        loop {
            let log = FullNodeCommand::Log {
                session: session.into(),
                after: None,
            };
            let log = daemon.connect().await.request(log).await.unwrap();
            let mut entries = log.as_array().unwrap().iter();
            if entries.any(|entry| entry["body"]["event"]["id"] == event) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(60), consumed)
        .await
        .expect("the Session did not consume the input");
}

/// Wait until the Log of `session` reads on `node` as it does on `holder`, which has some of it.
async fn until_followed(node: &Daemon, holder: &Daemon, session: &str) {
    let log = async |daemon: &Daemon| {
        let log = FullNodeCommand::Log {
            session: session.into(),
            after: None,
        };
        daemon.connect().await.request(log).await.unwrap()
    };
    let followed = async {
        loop {
            let there = log(holder).await;
            if !there.as_array().unwrap().is_empty() && log(node).await == there {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(60), followed)
        .await
        .expect("the node did not follow the Session");
}

/// Have the daemon stand still, or go on, as `signal` says.
fn signal(daemon: &Daemon, signal: &str) {
    let process = daemon.child.id().unwrap().to_string();
    let mut kill = std::process::Command::new("kill");
    let sent = kill.args([signal, &process]).status().unwrap();
    assert!(sent.success());
}

/// The node that holds `main` stands still, and the owner takes `main` over on the other, once they
/// confirmed it. Whoever waits at the first for an outcome that only it could have had is told
/// where `main` is instead.
#[tokio::test]
async fn the_owner_takes_a_session_over_from_a_node_out_of_reach() {
    let server = MockServer::start().await;
    let config = Daemon::config(&server, "openai-compatible");
    let slow = ResponseTemplate::new(200).set_delay(Duration::from_secs(300));
    Mock::given(path("/chat/completions"))
        .respond_with(slow)
        .mount(&server)
        .await;
    let first = home_with_config(&config);
    initialize_with_address(first.path(), free_address()).await;
    let mut founder = Daemon::start_home(first).await;
    let ticket = invite(&founder).await;
    let second = tempfile::tempdir().unwrap();
    let joined = enco(second.path(), &["join", &ticket, "--name", "second"]).await;
    assert!(joined.status.success(), "{}", stderr(&joined));
    let mut joined = Daemon::serve_home(second).await;
    until_members(&joined, 2).await;
    until_opens(&joined, "ENCO_TEST_API_KEY").await;
    let [here, there] = [&founder, &joined].map(|daemon| daemon.root.path().to_owned());
    let hello = ["send", "--session", "main", "hello"];
    let created = enco(&there, &hello).await;
    assert!(created.status.success(), "{}", stderr(&created));
    until_logged(&joined, "main", "attempt_started", 1).await;
    until_followed(&founder, &joined, "main").await;
    let refused = enco(&here, &["takeover", "main", "--confirm"]).await;
    assert!(!refused.status.success());
    let instead = format!("run `enco roam main {NODE}`");
    assert!(stderr(&refused).contains(&instead), "{}", stderr(&refused));

    signal(&founder, "-TERM");
    founder.exit_with_log().await;
    // The Run the other has a part of ends here, and the input to wait for starts the next.
    let halted = enco(&there, &["halt", "--session", "main"]).await;
    assert!(halted.status.success(), "{}", stderr(&halted));
    let waiting = tokio::process::Command::new(env!("CARGO_BIN_EXE_enco"))
        .args(["send", "--wait", "--session", "main", "work on it"])
        .env("ENCO_HOME", &there)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    until_logged(&joined, "main", "attempt_started", 2).await;
    signal(&joined, "-STOP");
    founder.restart().await;
    let explained = enco(&here, &["takeover", "main"]).await;
    assert!(explained.status.success(), "{}", stderr(&explained));
    let explained = String::from_utf8(explained.stdout).unwrap();
    assert!(
        explained.starts_with(
            "`main` is on `second`, which is not connected now. The copy here ends at"
        ),
        "{explained}"
    );
    let how = "To go ahead, run `enco takeover main --confirm`.";
    assert_eq!(explained.lines().last(), Some(how));
    let now_here = format!("`main` is on `{NODE}` now.\n");
    let already = format!("`main` is already on `{NODE}`.\n");
    for said in [now_here, already] {
        let taken = enco(&here, &["takeover", "main", "--confirm"]).await;
        assert!(taken.status.success(), "{}", stderr(&taken));
        assert_eq!(String::from_utf8(taken.stdout).unwrap(), said);
    }

    signal(&joined, "-CONT");
    let waited = tokio::time::timeout(Duration::from_secs(60), waiting.wait_with_output());
    let waited = waited.await.unwrap().unwrap();
    assert!(waited.status.success(), "{}", stderr(&waited));
    let note = format!("`main` was taken over on `{NODE}` before this had an outcome.");
    assert!(stderr(&waited).contains(&note), "{}", stderr(&waited));
    let sent: serde_json::Value = serde_json::from_slice(&waited.stdout).unwrap();
    assert_eq!(sent["holder"]["name"], NODE, "{sent}");
    assert!(sent["end"].is_null(), "{sent}");
    joined.stop().await;
    founder.stop().await;
}

/// Wait until the Log of `session` on `daemon` has `count` entries of `kind`.
async fn until_logged(daemon: &Daemon, session: &str, kind: &str, count: usize) {
    let logged = async {
        loop {
            let log = FullNodeCommand::Log {
                session: session.into(),
                after: None,
            };
            let log = daemon.connect().await.request(log).await.unwrap();
            let entries = log.as_array().unwrap().iter();
            if entries
                .filter(|entry| entry["body"]["kind"] == kind)
                .count()
                == count
            {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(60), logged)
        .await
        .expect("the Log did not come to hold them");
}

/// A node removed while it serves stops by itself, whether it reads its removal in its own log
/// or is told by the member it is connected with, and is refused when it is started again. What is
/// said to a root it held waits where it was said, which tells until when, and is answered there
/// once the owner takes the root over.
#[tokio::test]
async fn a_removed_node_stops_and_does_not_start_again() {
    let server = MockServer::start().await;
    let here = serde_json::json!({"role": "assistant", "content": "here"});
    Mock::given(path("/chat/completions"))
        .respond_with(response(here, "stop"))
        .mount(&server)
        .await;
    let config = Daemon::config(&server, "openai-compatible");
    let first = home_with_config(&config);
    initialize_with_address(first.path(), free_address()).await;
    let mut founder = Daemon::start_home(first).await;
    let ticket = invite(&founder).await;
    let second = tempfile::tempdir().unwrap();
    let joined = enco(second.path(), &["join", &ticket, "--name", "second"]).await;
    assert!(joined.status.success(), "{}", stderr(&joined));
    let mut joined = Daemon::serve_home(second).await;
    until_members(&founder, 2).await;
    until_members(&joined, 2).await;
    until_opens(&joined, "ENCO_TEST_API_KEY").await;
    let hello = ["send", "--wait", "--session", "notes", "hello"];
    let said = enco(joined.root.path(), &hello).await;
    assert!(said.status.success(), "{}", stderr(&said));
    until_followed(&founder, &joined, "notes").await;

    let removed = enco(founder.root.path(), &["node", "remove", "second"]).await;
    assert!(removed.status.success(), "{}", stderr(&removed));
    let report = String::from_utf8_lossy(&removed.stdout);
    assert!(report.contains("ENCO_TEST_API_KEY"), "{report}");
    until_members(&founder, 1).await;
    let said = ["send", "--wait", "--session", "notes", "anyone there?"];
    let mut waiting = tokio::process::Command::new(env!("CARGO_BIN_EXE_enco"))
        .args(said)
        .env("ENCO_HOME", founder.root.path())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut told = BufReader::new(waiting.stderr.take().unwrap()).lines();
    let note = told.next_line().await.unwrap().unwrap();
    let waits = "`notes` is on `second`, which was removed from the Space. This waits here. From ";
    let goes_on = format!(
        " on, `notes` goes on here, on `{NODE}`, by itself. To have it go on here now, run `enco takeover notes`."
    );
    assert!(note.contains(waits) && note.ends_with(&goes_on), "{note}");
    let taken = enco(founder.root.path(), &["takeover", "notes", "--confirm"]).await;
    assert!(taken.status.success(), "{}", stderr(&taken));
    let answered = tokio::time::timeout(Duration::from_secs(60), waiting.wait_with_output());
    let answered = answered.await.unwrap().unwrap();
    let sent: serde_json::Value = serde_json::from_slice(&answered.stdout).unwrap();
    assert_eq!(sent["end"]["kind"], "completed", "{sent}");

    let (status, log) = joined.exit_with_log().await;
    assert!(!status.success());
    let reason = "this node was removed from its Space";
    assert!(log.contains(reason), "{log}");
    for command in [&["serve"][..], &["init"], &["join", &ticket]] {
        let refused = enco(joined.root.path(), command).await;
        assert!(!refused.status.success(), "{command:?}");
        let said = stderr(&refused);
        assert!(
            said.contains(reason) && said.contains("ENCO_HOME"),
            "{said}"
        );
    }
    founder.stop().await;
}

/// The words on standard output of `enco` with `arguments` in the home at `root`, which succeeds.
async fn printed(root: &Path, arguments: &[&str]) -> String {
    let output = enco(root, arguments).await;
    assert!(
        output.status.success(),
        "{arguments:?}: {}",
        stderr(&output)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// Joined with `--witness`, a node keeps no more in its home than its store and the keys of its
/// link, also when the option is left out as it tries again. It answers what every member does, and
/// for the rest it names the nodes to go to.
#[tokio::test]
async fn a_witness_joins_and_says_where_everything_else_is_done() {
    let server = MockServer::start().await;
    let config = Daemon::config(&server, "openai-compatible");
    let first = home_with_config(&config);
    initialize_with_address(first.path(), free_address()).await;
    let mut founder = Daemon::start_home(first).await;
    let ticket = invite(&founder).await;
    let second = tempfile::tempdir().unwrap();
    let taken = ["join", &ticket, "--name", NODE, "--witness"];
    let taken = enco(second.path(), &taken).await;
    let said = stderr(&taken);
    assert!(said.contains("already named test-node"), "{said}");
    let again = ["join", &ticket, "--name", "witness"];
    let joined = printed(second.path(), &again).await;
    let said = "This node: witness, a witness of its Space, which only votes.";
    assert!(joined.contains(said), "{joined}");
    for of_a_full_node in ["config.toml", "workspace", "sdk", ".data/keys/secrets.key"] {
        let path = second.path().join(of_a_full_node);
        assert!(!path.exists(), "{of_a_full_node}");
    }

    let mut witness = Daemon::serve_home(second).await;
    until_members(&founder, 2).await;
    until_members(&witness, 2).await;
    let (here, there) = (witness.root.path(), founder.root.path());
    let status = printed(here, &["status"]).await;
    let only_votes = "This node only votes: it has no Sessions, channels or secrets.";
    assert!(status.contains(only_votes), "{status}");
    for home in [here, there] {
        let listed = printed(home, &["node", "list"]).await;
        let line = listed.lines().find(|line| line.starts_with("- `witness`"));
        assert!(line.unwrap().contains(" · only votes · "), "{listed}");
    }
    for command in [
        &["send", "hello"][..],
        &["apply"],
        &["secret", "list"],
        &["node", "invite"],
    ] {
        let refused = enco(here, command).await;
        assert!(!refused.status.success(), "{command:?}");
        let said = stderr(&refused);
        assert!(said.contains("use that command on `test-node`"), "{said}");
    }

    // The owner is told so before typing a value: the command ends while its input stays open.
    let mut setting = tokio::process::Command::new(env!("CARGO_BIN_EXE_enco"))
        .args(["secret", "set", "token"])
        .env("ENCO_HOME", here)
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let typing = setting.stdin.take();
    let ended = tokio::time::timeout(Duration::from_secs(60), setting.wait_with_output());
    let said = stderr(&ended.await.unwrap().unwrap());
    assert!(said.contains("use that command on `test-node`"), "{said}");
    drop(typing);

    // The owner says of a full node that it is often offline; of a witness there is nothing to say.
    let address = free_address().to_string();
    let declare = ["node", "set", "--address", &address];
    let declared = printed(here, &declare).await;
    assert!(
        declared.starts_with("`witness` · only votes · declares"),
        "{declared}"
    );
    let refused = enco(here, &["node", "set", "--no-addresses", "--often-offline"]).await;
    assert!(!refused.status.success());
    let said = stderr(&refused);
    assert!(said.contains("always counts as always on"), "{said}");
    let listed = printed(here, &["node", "list"]).await;
    assert!(listed.contains(&address), "nothing was recorded: {listed}");
    let declared = printed(there, &["node", "set", "--often-offline"]).await;
    assert!(
        declared.starts_with("`test-node` · often offline"),
        "{declared}"
    );
    let listed = printed(there, &["node", "list"]).await;
    assert!(
        listed.contains("- `test-node` (this node) · often offline"),
        "{listed}"
    );
    let declared = printed(there, &["node", "set", "--always-on"]).await;
    assert!(
        declared.starts_with("`test-node` · always on"),
        "{declared}"
    );

    // Started again, it is a witness still: what it is stands in the Space's record of it.
    witness.stop().await;
    witness.restart().await;
    until_members(&witness, 2).await;
    witness.stop().await;
    founder.stop().await;
}

/// Wait until `daemon` satisfies `reached`, read from its status, within a bound.
async fn until_status(daemon: &Daemon, reached: impl Fn(&serde_json::Value) -> bool) {
    let waiting = async {
        while !reached(&daemon.status().await) {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    let waited = tokio::time::timeout(Duration::from_secs(60), waiting).await;
    waited.expect("the status never came to say so");
}

/// A laptop joined and went away. Two more nodes joined meanwhile, and one of those records what
/// the Space decides once the founder was gone for a while. The laptop has no record of it, and it
/// cannot dial the laptop: the laptop learns of it from the founder, and goes on.
#[tokio::test]
async fn a_node_that_was_away_goes_on_with_nodes_that_joined_meanwhile() {
    let server = MockServer::start().await;
    let config = Daemon::config(&server, "openai-compatible");
    let first = home_with_config(&config);
    initialize_with_address(first.path(), free_address()).await;
    let mut founder = Daemon::start_home(first).await;
    let homes = [(); 3].map(|()| tempfile::tempdir().unwrap());
    let [laptop, second, witness] = homes;
    for (home, name) in [(&laptop, "laptop"), (&second, "second")] {
        let ticket = invite(&founder).await;
        printed(home.path(), &["join", &ticket, "--name", name]).await;
    }
    let ticket = invite(&founder).await;
    let join = ["join", &ticket, "--name", "witness", "--witness"];
    printed(witness.path(), &join).await;

    // The second listens at the address it declares once it runs anew.
    let mut second = Daemon::serve_home(second).await;
    let address = free_address().to_string();
    printed(second.root.path(), &["node", "set", "--address", &address]).await;
    second.stop().await;
    second.restart().await;
    let mut witness = Daemon::serve_home(witness).await;
    let links = |status: &serde_json::Value| {
        let links = status["node"]["links"].as_object().unwrap().values();
        links.filter(|state| state["kind"] == "connected").count()
    };
    until_status(&founder, |status| links(status) == 2).await;
    let voters = ["node", "voters", NODE, "second", "witness"];
    let named = printed(founder.root.path(), &voters).await;
    assert!(named.contains("vote now"), "{named}");

    // Two of the voters go on without the founder once they have met.
    until_status(&second, |status| links(status) == 2).await;
    founder.stop().await;
    printed(second.root.path(), &["send", "--session", "work", "hello"]).await;
    founder.restart().await;
    let mut laptop = Daemon::serve_home(laptop).await;
    let members = |status: &serde_json::Value| {
        let members = status["node"]["members"].as_array();
        members.unwrap().len()
    };
    until_status(&laptop, |status| members(status) == 4).await;
    printed(laptop.root.path(), &["send", "--session", "notes", "hello"]).await;

    for daemon in [&mut laptop, &mut witness, &mut second, &mut founder] {
        daemon.stop().await;
    }
}

#[tokio::test]
async fn joining_refusals_guide_to_the_step_that_resolves_them() {
    let server = MockServer::start().await;
    let config = Daemon::config(&server, "openai-compatible");
    let first = home_with_config(&config);
    initialize_with_address(first.path(), free_address()).await;
    let mut founder = Daemon::start_home(first).await;
    let ticket = invite(&founder).await;

    // A home whose store was created to join but has not joined: serve and init both refuse,
    // naming `enco join`. The home itself is an empty directory before that.
    let second = tempfile::tempdir().unwrap();
    let paths = Paths {
        home: Home::new(second.path().to_path_buf()).unwrap(),
    };
    let entering =
        |_| Ok::<_, enco_host::OpenStoreError>(entrant(&paths, "second", Addresses::default()));
    let store = paths.store();
    let joining = SpaceStore::joining(&store, JoinAs::FullNode, entering);
    joining.await.unwrap();
    let serve = enco(second.path(), &["serve"]).await;
    assert!(!serve.status.success());
    assert!(stderr(&serve).contains("enco join"), "{}", stderr(&serve));
    let init = enco(second.path(), &["init"]).await;
    assert!(!init.status.success());
    assert!(stderr(&init).contains("enco join"), "{}", stderr(&init));

    // What it joins as was settled then: a witness needs a home of its own.
    let witness = ["join", &ticket, "--name", "second", "--witness"];
    let witness = enco(second.path(), &witness).await;
    assert!(!witness.status.success());
    let said = stderr(&witness);
    assert!(
        said.contains("set ENCO_HOME to another directory"),
        "{said}"
    );

    // The join completes.
    let joined = enco(second.path(), &["join", &ticket, "--name", "second"]).await;
    assert!(joined.status.success(), "{}", stderr(&joined));

    // Afterwards init is refused, naming `enco serve`.
    let init = enco(second.path(), &["init"]).await;
    assert!(!init.status.success());
    assert!(stderr(&init).contains("enco serve"), "{}", stderr(&init));

    // A third home with the same ticket is refused: another node has used it.
    let third = tempfile::tempdir().unwrap();
    let reused = enco(third.path(), &["join", &ticket, "--name", "third"]).await;
    assert!(!reused.status.success());
    assert!(
        stderr(&reused).contains("another node has used the ticket"),
        "{}",
        stderr(&reused)
    );

    // The founder's home itself cannot join: it founded a Space of its own.
    founder.stop().await;
    let own = enco(founder.root.path(), &["join", &ticket]).await;
    assert!(!own.status.success());
}

#[tokio::test]
async fn a_node_declares_a_relay_and_an_address_and_admits_a_joiner_through_the_relay() {
    let server = MockServer::start().await;
    let config = Daemon::config(&server, "openai-compatible");
    let first = home_with_config(&config);
    // `enco init` declares no address and no relay.
    initialize(first.path()).await;
    let mut founder = Daemon::start_home(first).await;
    let json = |output: &Output| -> serde_json::Value {
        assert!(output.status.success(), "{}", stderr(output));
        serde_json::from_slice(&output.stdout).unwrap()
    };

    // A node that nothing reaches issues no ticket, and is told how to be reached.
    let refused = enco(founder.root.path(), &["node", "invite"]).await;
    assert!(!refused.status.success());
    assert!(
        stderr(&refused).contains("enco node set"),
        "{}",
        stderr(&refused)
    );

    // The relay is served as soon as it is declared, and declaring it again keeps its
    // certificate.
    let relay = format!("https://127.0.0.1:{}", free_tcp_port());
    let set_relay = ["node", "set", "--relay", &relay, "--json"];
    let declared = json(&enco(founder.root.path(), &set_relay).await);
    let certificate = declared["member"]["relay"]["certificate"].clone();
    assert!(declared.get("unbound_ports").is_none(), "{declared}");
    let again = json(&enco(founder.root.path(), &set_relay).await);
    assert_eq!(again["member"]["relay"]["certificate"], certificate);
    let listed = enco(founder.root.path(), &["node", "list"]).await;
    let listed = String::from_utf8_lossy(&listed.stdout);
    assert!(listed.contains(NODE) && listed.contains(&relay), "{listed}");

    // With no address declared, the ticket reaches the founder through its relay.
    let ticket = invite(&founder).await;
    let second = tempfile::tempdir().unwrap();
    let joined = enco(second.path(), &["join", &ticket, "--name", "second"]).await;
    assert!(joined.status.success(), "{}", stderr(&joined));
    let mut joined = Daemon::serve_home(second).await;
    until_members(&founder, 2).await;
    until_members(&joined, 2).await;
    until_opens(&joined, "ENCO_TEST_API_KEY").await;

    // A port the node did not bind as it started is listened at once Enco restarts, and the
    // status asks the owner to restart until then.
    let address = free_address().to_string();
    let set_address = ["node", "set", "--address", &address, "--json"];
    let declared = json(&enco(founder.root.path(), &set_address).await);
    let port = address.rsplit_once(':').unwrap().1.parse::<u16>().unwrap();
    assert_eq!(declared["unbound_ports"], serde_json::json!([port]));
    let status = json(&enco(founder.root.path(), &["status", "--json"]).await);
    let attention = status["needs_attention"].as_array().unwrap();
    let unbound = attention
        .iter()
        .find(|item| item["kind"] == "ports_unbound");
    assert!(unbound.is_some(), "{status}");
    assert_eq!(unbound.unwrap()["next"]["first"][0]["action"], "restart");
    founder.stop().await;
    founder.restart().await;
    let listed = json(&enco(founder.root.path(), &["node", "list", "--json"]).await);
    assert!(listed.get("unserved").is_none(), "{listed}");

    // Running no relay keeps the address.
    let stopped = json(
        &enco(
            founder.root.path(),
            &["node", "set", "--no-relay", "--json"],
        )
        .await,
    );
    assert!(stopped["member"]["relay"].is_null(), "{stopped}");
    assert_eq!(stopped["member"]["addresses"], serde_json::json!([address]));

    joined.stop().await;
    founder.stop().await;
}
