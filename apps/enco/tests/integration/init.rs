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
    // Only this user reads the private key, in a directory only this user enters.
    let key_file = daemon.root.path().join(".data/keys/secrets.key");
    let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&key_file), 0o600);
    assert_eq!(mode(key_file.parent().unwrap()), 0o700);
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
