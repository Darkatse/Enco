//! `enco init` founds the home's Space with this node as its first member, which `enco serve`
//! requires and which keeps its name.
#![expect(
    clippy::unwrap_used,
    reason = "fixture helpers fail the test by panicking"
)]
use crate::{protocol, support};
use protocol::Command;
use std::{os::unix::fs::PermissionsExt, path::Path, process::Output, time::Duration};
use support::*;
use wiremock::MockServer;

/// Run `enco` with `arguments` in the home at `root` until it ends.
async fn enco(root: &Path, arguments: &[&str]) -> Output {
    let output = tokio::process::Command::new(env!("CARGO_BIN_EXE_enco"))
        .args(arguments)
        .env("PATH", without_git(root))
        .env("ENCO_HOME", root)
        .kill_on_drop(true)
        .output();
    tokio::time::timeout(Duration::from_secs(60), output)
        .await
        .unwrap()
        .unwrap()
}

#[tokio::test]
async fn init_founds_the_space_with_the_named_node_and_keeps_its_name() {
    let server = MockServer::start().await;
    let mut daemon = Daemon::start(&server, "openai-compatible").await;
    // Only this user reads the private keys, in a directory only this user enters. The daemon
    // runs, so `enco serve` took them for the ones the founder's record names.
    let keys = daemon.root.path().join(".data/keys");
    let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    for key_file in ["secrets.key", "identity.key", "endpoint.key"] {
        assert_eq!(mode(&keys.join(key_file)), 0o600, "{key_file}");
    }
    assert_eq!(mode(&keys), 0o700);
    let status = daemon
        .connect()
        .await
        .request(Command::Status {
            output: protocol::Output::Json,
        })
        .await
        .unwrap();
    let members = &status["node"]["control_plane"]["members"];
    assert_eq!(members.as_array().unwrap().len(), 1);
    assert_eq!(members[0]["name"], NODE);
    assert_eq!(members[0]["node"], status["node"]["node"]);
    daemon.stop().await;

    // A node is not renamed.
    let renamed = enco(daemon.root.path(), &["init", "--name", "renamed"]).await;
    assert!(!renamed.status.success());
    let again = enco(daemon.root.path(), &["init", "--name", NODE]).await;
    assert!(
        again.status.success(),
        "{}",
        String::from_utf8_lossy(&again.stderr)
    );
}

#[tokio::test]
async fn serve_refuses_a_home_whose_identity_key_is_another_nodes() {
    let (home, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    initialize(home.path()).await;
    initialize(other.path()).await;
    let key_file = |root: &Path| root.join(".data/keys/identity.key");
    std::fs::copy(key_file(other.path()), key_file(home.path())).unwrap();
    let output = enco(home.path(), &["serve"]).await;
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("identity.key"), "{error}");
}

#[tokio::test]
async fn serve_refuses_a_home_that_was_never_initialized() {
    let server = MockServer::start().await;
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join(".data")).unwrap();
    std::fs::write(
        root.path().join("config.toml"),
        Daemon::config(&server, "openai-compatible"),
    )
    .unwrap();
    let output = enco(root.path(), &["serve"]).await;
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("enco init"), "{error}");
}
