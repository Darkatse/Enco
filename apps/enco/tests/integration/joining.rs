//! A second node joins the founder's Space with a ticket, over real `enco` processes.
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "fixture helpers fail the test by panicking"
)]
use crate::{paths::Paths, protocol, protocol::Command, support};
use enco_core::Addresses;
use enco_host::{Entrant, SqliteStore, secrets::ensure_key_pair};
use enco_link::Keys;
use std::{
    net::{Ipv4Addr, SocketAddr, UdpSocket},
    path::Path,
    process::Output,
    sync::atomic::{AtomicU16, Ordering},
    time::Duration,
};
use support::*;
use wiremock::MockServer;

/// A loopback address for a node to declare, at a port that is free and stays free until the
/// node binds it.
///
/// The ports lie below the range the system assigns from, and each is handed out once. So no
/// socket that asks the system for a port, in this process or another, takes one in between.
fn free_address() -> SocketAddr {
    static HANDED_OUT: AtomicU16 = AtomicU16::new(0);
    // Processes that run at once start apart.
    let start = u16::try_from(std::process::id() % 100).unwrap() * 100;
    loop {
        let port = 20_000 + (start + HANDED_OUT.fetch_add(1, Ordering::Relaxed)) % 10_000;
        if UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port)).is_ok() {
            return (Ipv4Addr::LOCALHOST, port).into();
        }
    }
}

/// What the node named `name` brings to a Space, over the key files of the home at `paths` as
/// `enco` lays them out, declaring `addresses`.
fn entrant(paths: &Paths, name: &str, addresses: Addresses) -> Entrant {
    let link = Keys::ensure(&paths.link_keys()).unwrap();
    Entrant {
        name: name.parse().unwrap(),
        sealing_key: ensure_key_pair(&paths.secrets_key()).unwrap(),
        identity_key: link.identity_key,
        endpoint: link.endpoint,
        addresses,
    }
}

/// Found the home's Space through the store as `enco init` founds it, with the same key files
/// but declaring `address`, then run `enco init`, which writes the home's configuration.
async fn initialize_with_address(root: &Path, address: SocketAddr) {
    let paths = Paths {
        home: root.to_path_buf(),
    };
    let founder = || anyhow::Ok(entrant(&paths, NODE, Addresses::new([address]).unwrap()));
    SqliteStore::found(&paths.store(), founder).await.unwrap();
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
        .request(Command::Invite {})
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
            let listed = status["node"]["control_plane"]["members"]
                .as_array()
                .unwrap();
            let links = status["node"]["links"].as_object().unwrap();
            let connected = |standing: &serde_json::Value| standing["kind"] == "connected";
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
                .request(Command::Secrets {
                    output: protocol::Output::Json,
                })
                .await
                .unwrap();
            let kept = secrets["kept"].as_array().unwrap();
            let open = kept
                .iter()
                .any(|secret| secret["name"] == name && secret["standing"]["kind"] == "open");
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

    joined.stop().await;
    founder.stop().await;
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
        home: second.path().to_path_buf(),
    };
    let entering =
        || Ok::<_, enco_kernel::StoreError>(entrant(&paths, "second", Addresses::default()));
    SqliteStore::joining(&paths.store(), entering)
        .await
        .unwrap();
    let serve = enco(second.path(), &["serve"]).await;
    assert!(!serve.status.success());
    assert!(stderr(&serve).contains("enco join"), "{}", stderr(&serve));
    let init = enco(second.path(), &["init"]).await;
    assert!(!init.status.success());
    assert!(stderr(&init).contains("enco join"), "{}", stderr(&init));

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
