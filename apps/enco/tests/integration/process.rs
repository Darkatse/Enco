#![expect(
    clippy::unwrap_used,
    reason = "helpers outside #[test] functions fail the test by panicking"
)]
use crate::{client, protocol};

use crate::support;

use enco_core::*;
use protocol::{Command, FullNodeCommand};
use serde_json::json;
use std::{os::unix::fs::MetadataExt, path::Path, process::Stdio, time::Duration};
use support::*;
use wiremock::{Mock, MockServer, matchers::path};

async fn reject_second_serve(root: &Path) {
    let output = tokio::time::timeout(
        Duration::from_secs(10),
        tokio::process::Command::new(env!("CARGO_BIN_EXE_enco"))
            .arg("serve")
            .env("ENCO_HOME", root)
            .kill_on_drop(true)
            .output(),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(!output.status.success());
}

#[tokio::test]
async fn node_lock_is_held_while_serving_and_until_shutdown_is_quiescent() {
    let server = MockServer::start().await;
    embeddings(&server).await;
    Mock::given(path("/chat/completions"))
        .respond_with(response(
            tool_message("read", "fs_read", json!({"path": "held"})),
            "tool_calls",
        ))
        .mount(&server)
        .await;
    let mut daemon = Daemon::start(&server, "openai-compatible").await;
    reject_second_serve(daemon.root.path()).await;
    let mut client = daemon.connect().await;
    client
        .request(Command::Status {
            output: protocol::Output::Json,
        })
        .await
        .unwrap();

    // fs_read does not observe cancellation, so a FIFO read holds shutdown open
    // until this test closes its writer, without sleeps.
    let fifo = daemon.root.path().join("workspace/held");
    assert!(
        std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap()
            .success()
    );
    client.subscribe("main").await.unwrap();
    client
        .send(FullNodeCommand::Send {
            files: Vec::new(),
            session: "main".into(),
            text: "read held".into(),
            event_id: EventId::new(),
            subscribe: false,
        })
        .await
        .unwrap();
    let writer = tokio::time::timeout(
        Duration::from_secs(30),
        tokio::fs::OpenOptions::new().write(true).open(&fifo),
    )
    .await
    .unwrap()
    .unwrap();
    let socket = daemon.root.path().join(".data/enco.sock");
    let inode = std::fs::metadata(&socket).unwrap().ino();
    assert!(
        std::process::Command::new("kill")
            .args(["-TERM", &daemon.child.id().unwrap().to_string()])
            .status()
            .unwrap()
            .success()
    );
    tokio::time::timeout(Duration::from_secs(10), async {
        while client.reader.next_line().await.unwrap().is_some() {}
    })
    .await
    .unwrap();
    reject_second_serve(daemon.root.path()).await;
    assert!(daemon.child.try_wait().unwrap().is_none());
    assert_eq!(std::fs::metadata(&socket).unwrap().ino(), inode);

    drop(writer);
    assert!(
        tokio::time::timeout(Duration::from_secs(10), daemon.child.wait())
            .await
            .unwrap()
            .unwrap()
            .success()
    );
    assert!(!socket.exists());
    let lock = std::fs::File::options()
        .write(true)
        .open(daemon.root.path().join(".data/enco.lock"))
        .unwrap();
    lock.try_lock().unwrap();
}

async fn process_model(server: &MockServer) {
    embeddings(server).await;
    Mock::given(path("/chat/completions"))
        .respond_with(|request: &wiremock::Request| {
            let body: serde_json::Value = serde_json::from_slice(&request.body).unwrap();
            let messages = body["messages"].as_array().unwrap();
            if messages.iter().any(|message| message["role"] == "tool") {
                return response(
                    json!({ "role": "assistant", "content": "recovered" }),
                    "stop",
                );
            }
            let command = "echo $$ > shell.pid; echo run >> marker.txt; \
                    printf ready > ../ready; exec sleep 60";
            let message = tool_message("shell-call", "shell_exec", json!({ "command": command }));
            response(message, "tool_calls")
        })
        .mount(server)
        .await;
}

async fn started(daemon: &Daemon, client: &mut client::Client) {
    assert!(
        std::process::Command::new("mkfifo")
            .arg(daemon.root.path().join("ready"))
            .status()
            .unwrap()
            .success()
    );
    client.subscribe("main").await.unwrap();
    client
        .send(FullNodeCommand::Send {
            files: Vec::new(),
            session: "main".into(),
            text: "run the test command".into(),
            event_id: EventId::new(),
            subscribe: false,
        })
        .await
        .unwrap();
    tokio::time::timeout(
        Duration::from_secs(30),
        tokio::fs::read_to_string(daemon.root.path().join("ready")),
    )
    .await
    .unwrap()
    .unwrap();
}

#[tokio::test]
async fn killed_daemon_settles_unknown_without_reexecuting_a_side_effect() {
    let server = MockServer::start().await;
    process_model(&server).await;
    let mut daemon = Daemon::start(&server, "openai-compatible").await;
    let mut client = daemon.connect().await;
    started(&daemon, &mut client).await;
    daemon.stop().await;
    let pid = std::fs::read_to_string(daemon.root.path().join("workspace/shell.pid")).unwrap();
    let _ = std::process::Command::new("kill")
        .args(["-TERM", pid.trim()])
        .status();
    daemon.restart().await;
    let mut client = daemon.connect().await;
    client.subscribe("main").await.unwrap();
    let log: Vec<Entry> = serde_json::from_value(
        client
            .request(FullNodeCommand::Log {
                session: "main".into(),
                after: None,
            })
            .await
            .unwrap(),
    )
    .unwrap();
    if !log
        .iter()
        .any(|e| matches!(e.body, EntryBody::RunEnded { .. }))
    {
        finish(&mut client).await;
    }
    let log: Vec<Entry> = serde_json::from_value(
        client
            .request(FullNodeCommand::Log {
                session: "main".into(),
                after: None,
            })
            .await
            .unwrap(),
    )
    .unwrap();
    assert!(log.iter().any(|entry| match &entry.body {
        EntryBody::ToolCallSettled {
            result:
                StoredOutcome {
                    outcome: Settlement::Unknown { failure },
                    ..
                },
            ..
        } => failure.code == code::INTERRUPTED,
        _ => false,
    }));
    assert!(matches!(
        log.last().unwrap().body,
        EntryBody::RunEnded {
            end: RunEnd::Interrupted,
            ..
        }
    ));
    assert_eq!(
        std::fs::read_to_string(daemon.root.path().join("workspace/marker.txt")).unwrap(),
        "run\n"
    );
    // The interrupted Run ended before this: the CLI reports the Run of the new input.
    let output = tokio::time::timeout(
        Duration::from_secs(30),
        tokio::process::Command::new(env!("CARGO_BIN_EXE_enco"))
            .args(["send", "--wait", "continue"])
            .env("ENCO_HOME", daemon.root.path())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(result["end"], json!(RunEnd::Completed));
    daemon.stop().await;
}

/// Whether the process that wrote `shell.pid` in the workspace of `daemon` is still there.
fn shell_runs(daemon: &Daemon) -> bool {
    let pid = std::fs::read_to_string(daemon.root.path().join("workspace/shell.pid")).unwrap();
    let asked = std::process::Command::new("kill")
        .args(["-0", pid.trim()])
        .stderr(Stdio::null())
        .status();
    asked.unwrap().success()
}

/// Enco stops while a command goes on in the background, in order or killed. In order, the command
/// stops with it. Either way the Agent reads after the next start that it was cut off.
#[tokio::test]
async fn the_agent_reads_that_a_command_was_cut_off_when_enco_stopped() {
    for killed in [false, true] {
        let server = MockServer::start().await;
        embeddings(&server).await;
        let model = |request: &wiremock::Request| {
            let body: serde_json::Value = serde_json::from_slice(&request.body).unwrap();
            let messages = body["messages"].as_array().unwrap();
            if messages.iter().any(|message| message["role"] == "tool") {
                return response(json!({"role": "assistant", "content": "noted"}), "stop");
            }
            let command =
                "echo $$ > shell.pid; echo started; printf ready > ../ready; exec sleep 60";
            let arguments = json!({ "command": command, "background": true });
            response(tool_message("serve", "shell_exec", arguments), "tool_calls")
        };
        let answers = Mock::given(path("/chat/completions")).respond_with(model);
        answers.mount(&server).await;
        let mut daemon = Daemon::start(&server, "openai-compatible").await;
        let mut client = daemon.connect().await;
        started(&daemon, &mut client).await;
        finish(&mut client).await;
        assert!(shell_runs(&daemon));
        let listed = &daemon.status().await["node"]["background_commands"];
        assert_eq!(listed.as_array().unwrap().len(), 1, "{listed}");
        assert_eq!(listed[0]["session"]["name"], "main");
        assert!(listed[0]["line"].as_str().unwrap().starts_with("echo $$"));
        if killed {
            daemon.stop().await;
            // It writes nothing more, so nothing stops it.
            let pid = daemon.root.path().join("workspace/shell.pid");
            let pid = std::fs::read_to_string(pid).unwrap();
            let ended = std::process::Command::new("kill").arg(pid.trim()).status();
            assert!(ended.unwrap().success());
        } else {
            let pid = daemon.child.id().unwrap().to_string();
            let asked = std::process::Command::new("kill")
                .args(["-TERM", &pid])
                .status();
            assert!(asked.unwrap().success());
            let (status, log) = daemon.exit_with_log().await;
            assert!(status.success(), "{log}");
            assert!(!shell_runs(&daemon));
        }

        daemon.restart().await;
        let mut client = daemon.connect().await;
        client.subscribe("main").await.unwrap();
        let log = FullNodeCommand::Log {
            session: "main".into(),
            after: None,
        };
        let log: Vec<Entry> = serde_json::from_value(client.request(log).await.unwrap()).unwrap();
        let runs = log
            .iter()
            .filter(|entry| matches!(entry.body, EntryBody::RunEnded { .. }));
        if runs.count() < 2 {
            finish(&mut client).await;
        }
        let listed = &daemon.status().await["node"]["background_commands"];
        assert_eq!(listed, &json!([]));
        let log = FullNodeCommand::Log {
            session: "main".into(),
            after: None,
        };
        let log: Vec<Entry> = serde_json::from_value(client.request(log).await.unwrap()).unwrap();
        let ends = log.iter().filter_map(|entry| match &entry.body {
            EntryBody::EventConsumed { event } => match &event.body {
                EventBody::BackgroundCommandEnded(ended) => Some(ended.end),
                _ => None,
            },
            _ => None,
        });
        assert_eq!(ends.collect::<Vec<_>>(), [BackgroundCommandEnd::CutOff]);
        // The Agent is asked once more, with the end of what the command wrote as what came last.
        let requests = server.received_requests().await.unwrap();
        let last: serde_json::Value =
            serde_json::from_slice(&requests.last().unwrap().body).unwrap();
        let read = last["messages"].as_array().unwrap().last().unwrap();
        assert!(read.to_string().contains("started"), "{read}");
        daemon.stop().await;
    }
}

#[tokio::test]
async fn cancelling_shell_reaps_the_owned_process_before_settlement() {
    let server = MockServer::start().await;
    process_model(&server).await;
    let mut daemon = Daemon::start(&server, "openai-compatible").await;
    let mut client = daemon.connect().await;
    started(&daemon, &mut client).await;
    let data = client
        .request(FullNodeCommand::Cancel {
            session: "main".into(),
        })
        .await
        .unwrap();
    assert_eq!(data["cancelled"], true);
    let entries = finish(&mut client).await;
    assert!(entries.iter().any(|entry| match &entry.body {
        EntryBody::ToolCallSettled {
            result:
                StoredOutcome {
                    outcome: Settlement::Unknown { failure },
                    ..
                },
            ..
        } => failure.code == code::CANCELLED,
        _ => false,
    }));
    assert!(matches!(
        entries.last().unwrap().body,
        EntryBody::RunEnded {
            end: RunEnd::Cancelled,
            ..
        }
    ));
    assert!(!shell_runs(&daemon));
    daemon.stop().await;
}
