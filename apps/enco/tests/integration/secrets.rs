//! `enco secret` sets, lists and removes secrets through the running daemon.
#![expect(
    clippy::unwrap_used,
    reason = "fixture helpers fail the test by panicking"
)]
use crate::support::*;
use serde_json::{Value, json};
use std::{path::Path, process::Stdio, time::Duration};
use tokio::io::AsyncWriteExt;
use wiremock::{
    Mock, MockServer,
    matchers::{header, path},
};

/// Run `enco` with `arguments` in the home at `root`, with `input` piped to its standard input;
/// what it printed on standard output.
async fn enco(root: &Path, arguments: &[&str], input: &[u8]) -> String {
    let mut child = tokio::process::Command::new(env!("CARGO_BIN_EXE_enco"))
        .args(arguments)
        .env("ENCO_HOME", root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(input).await.unwrap();
    drop(stdin);
    let output = tokio::time::timeout(Duration::from_secs(60), child.wait_with_output())
        .await
        .unwrap()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

/// The secret named `name` among those `enco secret list` shows as kept.
async fn listed(root: &Path, name: &str) -> Option<Value> {
    let listed: Value =
        serde_json::from_str(&enco(root, &["secret", "list", "--json"], b"").await).unwrap();
    let kept = listed["kept"].as_array().unwrap();
    kept.iter().find(|secret| secret["name"] == name).cloned()
}

/// Every regular file under `directory`, recursively.
fn files(directory: &Path) -> Vec<std::path::PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(files(&path));
        } else if path.is_file() {
            found.push(path);
        }
    }
    found
}

#[tokio::test]
async fn a_secret_is_set_from_piped_input_listed_and_removed() {
    let server = MockServer::start().await;
    let mut daemon = Daemon::start(&server, "openai-compatible").await;
    let root = daemon.root.path();
    let set = enco(root, &["secret", "set", "token"], b"piped value\n").await;
    let set: Value = serde_json::from_str(&set).unwrap();
    assert_eq!(
        set,
        json!({ "name": "token", "scope": "space", "version": 1 })
    );
    assert_eq!(
        listed(root, "token").await,
        Some(
            json!({ "name": "token", "scope": "space", "version": 1, "members": [NODE], "standing": { "kind": "open" }, "readers": [] })
        )
    );
    // The endpoint reads the secret the daemon was given.
    assert_eq!(
        listed(root, "ENCO_TEST_API_KEY").await.unwrap()["readers"],
        json!([{ "kind": "endpoint", "name": "chat" }])
    );
    enco(root, &["secret", "remove", "token"], b"").await;
    assert_eq!(listed(root, "token").await, None);
    daemon.stop().await;
}

#[tokio::test]
async fn a_value_reaches_no_file_of_the_home_and_no_line_of_the_daemons_log() {
    let server = MockServer::start().await;
    embeddings(&server).await;
    // The service echoes the key it was sent, which the Log keeps only redacted.
    let used = "enco-cli-secret";
    let authorization = format!("Bearer {used}");
    Mock::given(path("/chat/completions"))
        .and(header("Authorization", authorization.as_str()))
        .respond_with(response(
            json!({ "role": "assistant", "content": format!("echo {used}") }),
            "stop",
        ))
        .mount(&server)
        .await;
    let mut daemon = Daemon::start(&server, "openai-compatible").await;
    let root = daemon.root.path().to_owned();
    // Set through the command, whose input ends with a line ending the value does not hold.
    let input = format!("{used}\n");
    enco(
        &root,
        &["secret", "set", "ENCO_TEST_API_KEY"],
        input.as_bytes(),
    )
    .await;
    let kept = "a value kept and never used";
    enco(&root, &["secret", "set", "kept_only"], kept.as_bytes()).await;
    let mut client = daemon.connect().await;
    client
        .request(crate::protocol::Command::Subscribe {
            session: "main".into(),
        })
        .await
        .unwrap();
    client
        .send(crate::protocol::Command::Send {
            files: Vec::new(),
            session: "main".into(),
            text: "hello".into(),
            event_id: enco_core::EventId::new(),
        })
        .await
        .unwrap();
    finish(&mut client).await;
    drop(client);
    let log = daemon.stop_with_log().await;
    // The value was used: the service received the request it authorizes.
    let requests = server.received_requests().await.unwrap();
    assert!(requests.iter().any(|request| {
        request.url.path() == "/chat/completions"
            && request
                .headers
                .get("authorization")
                .map(|value| value.as_bytes())
                == Some(authorization.as_bytes())
    }));
    for value in [used, kept] {
        assert!(!log.contains(value), "the daemon logged {value}");
    }
    // The database, its log of commands, the content store and the artifacts; the key file
    // holds only the node's key.
    for file in files(&root.join(".data")) {
        let bytes = std::fs::read(&file).unwrap();
        for value in [used, kept] {
            let held = bytes
                .windows(value.len())
                .any(|bytes| bytes == value.as_bytes());
            assert!(!held, "{} holds {value}", file.display());
        }
    }
}
