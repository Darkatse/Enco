#![expect(clippy::unwrap_used, reason = "test fixtures fail with context")]
use crate::{protocol::ServerMessage, support::*};
use enco_core::{Entry, EntryBody, EventBody, SessionRecord};
use serde_json::{Value, json};
use std::{path::Path, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, UnixListener, UnixStream},
    sync::oneshot,
};
use tokio_util::sync::CancellationToken;
use wiremock::MockServer;

async fn command(home: &Path, args: &[&str]) -> std::process::Output {
    tokio::time::timeout(
        Duration::from_secs(30),
        tokio::process::Command::new(env!("CARGO_BIN_EXE_enco"))
            .args(args)
            .env("ENCO_HOME", home)
            .output(),
    )
    .await
    .unwrap()
    .unwrap()
}

async fn cli(home: &Path, args: &[&str]) -> Value {
    let output = command(home, args).await;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

/// A home whose first client reaches the daemon of `home` through the test, which hears once the
/// daemon has accepted that client's input.
fn forwarding_home(home: &Path) -> (tempfile::TempDir, oneshot::Receiver<()>) {
    let forwarding = tempfile::tempdir().unwrap();
    std::fs::create_dir(forwarding.path().join(".data")).unwrap();
    let listener = UnixListener::bind(forwarding.path().join(".data/enco.sock")).unwrap();
    let daemon = home.join(".data/enco.sock");
    let (accepted, once_accepted) = oneshot::channel();
    tokio::spawn(async move {
        let (client, _) = listener.accept().await.unwrap();
        let (mut requests, mut to_client) = client.into_split();
        let (messages, mut to_daemon) = UnixStream::connect(daemon).await.unwrap().into_split();
        tokio::spawn(async move { tokio::io::copy(&mut requests, &mut to_daemon).await });
        let mut messages = BufReader::new(messages).lines();
        let mut accepted = Some(accepted);
        while let Some(line) = messages.next_line().await.unwrap() {
            to_client
                .write_all(format!("{line}\n").as_bytes())
                .await
                .unwrap();
            if let ServerMessage::Ok { data, .. } = serde_json::from_str(&line).unwrap()
                && data["accepted"] == "new"
                && let Some(accepted) = accepted.take()
            {
                accepted.send(()).unwrap();
            }
        }
    });
    (forwarding, once_accepted)
}

/// The halt stops the Run that consumed the first input, and supersedes the second, which no Run
/// has consumed yet and none will.
#[tokio::test]
async fn halt_waits_for_the_run_and_each_waiting_send_learns_what_became_of_its_input() {
    let embeddings_server = MockServer::start().await;
    embeddings(&embeddings_server).await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let stop = CancellationToken::new();
    let server_stop = stop.clone();
    let (arrived, request) = oneshot::channel();
    let server = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        stream.read_exact(&mut [0; 1]).await.unwrap();
        arrived.send(()).unwrap();
        server_stop.cancelled().await;
        drop(stream);
    });
    let config = Daemon::config(&embeddings_server, "openai-compatible").replacen(
        &format!("base_url = {:?}", embeddings_server.uri()),
        &format!("base_url = \"http://{address}\""),
        1,
    );
    let mut daemon = Daemon::start_config(&config).await;
    let home = daemon.root.path().to_owned();
    let sender = tokio::spawn(async move { cli(&home, &["send", "--wait", "keep working"]).await });
    tokio::time::timeout(Duration::from_secs(30), request)
        .await
        .unwrap()
        .unwrap();
    let running = cli(daemon.root.path(), &["sessions"]).await;
    let id = running[0]["id"].as_str().unwrap();
    assert_eq!(running[0]["state"], "running");
    let (forwarding, accepted) = forwarding_home(daemon.root.path());
    let queued =
        tokio::spawn(
            async move { cli(forwarding.path(), &["send", "--wait", "and then this"]).await },
        );
    tokio::time::timeout(Duration::from_secs(30), accepted)
        .await
        .unwrap()
        .unwrap();
    let halted = cli(daemon.root.path(), &["halt"]).await;
    assert_eq!(halted["halted"]["sessions"][0]["id"], id);
    assert_eq!(halted["halted"]["halt_pending"], json!([]));
    let waited = sender.await.unwrap();
    assert_eq!(waited["end"]["kind"], "halted");
    let queued = queued.await.unwrap();
    assert_eq!(queued["superseded_by"]["kind"], "halt");
    assert!(queued["run"].is_null());
    let idle = cli(daemon.root.path(), &["sessions"]).await;
    assert_eq!(idle[0]["state"], "idle");
    let entries: Vec<Entry> =
        serde_json::from_value(cli(daemon.root.path(), &["log", "--session", id]).await).unwrap();
    assert!(entries.iter().any(|entry| matches!(
        &entry.body,
        EntryBody::EventConsumed { event } if matches!(&event.body, EventBody::Halt(..))
    )));
    stop.cancel();
    server.await.unwrap();
    daemon.stop().await;
}

/// Opening a Session under a new name creates it, so what is wrong with an input is found before,
/// whether or not the owner waits for the outcome.
#[tokio::test]
async fn a_refused_input_opens_no_session() {
    let service = MockServer::start().await;
    let mut daemon = Daemon::start(&service, "openai-compatible").await;
    let home = daemon.root.path();
    let nothing = "nothing to send";
    let missing = ["--file", "/missing/report.txt"];
    for (input, reason) in [
        (&[""][..], nothing),
        (&[" \n"], nothing),
        (&missing, missing[1]),
    ] {
        for wait in [&[][..], &["--wait"]] {
            let args = [&["send"], wait, input].concat();
            let refused = command(home, &args).await;
            assert!(!refused.status.success(), "{args:?}");
            let said = String::from_utf8_lossy(&refused.stderr);
            assert!(said.contains(reason), "{args:?}: {said}");
        }
    }
    assert_eq!(cli(home, &["sessions"]).await, json!([]));
    daemon.stop().await;
}

/// The archive frees the name while the daemon still reads the attachment, so the input opens the
/// next Session under that name; the client waits for what becomes of it there.
#[tokio::test]
async fn a_waiting_send_follows_the_session_its_input_went_to() {
    let service = hello_service().await;
    let mut daemon = Daemon::start(&service, "openai-compatible").await;
    let home = daemon.root.path().to_owned();
    let before = cli(&home, &["send", "--wait", "hello"]).await;
    let notes = home.join("notes.txt");
    let made = std::process::Command::new("mkfifo").arg(&notes).status();
    assert!(made.unwrap().success());
    let sender = tokio::spawn({
        let (home, notes) = (home.clone(), notes.to_str().unwrap().to_owned());
        async move { cli(&home, &["send", "--wait", "--file", &notes, "look"]).await }
    });
    // A pipe opens for writing once the daemon has opened it to read the attachment.
    let mut writing = tokio::fs::OpenOptions::new();
    let opened = writing.write(true).open(&notes);
    let mut pipe = tokio::time::timeout(Duration::from_secs(30), opened)
        .await
        .unwrap()
        .unwrap();
    cli(&home, &["archive", "main"]).await;
    pipe.write_all(b"some notes").await.unwrap();
    pipe.flush().await.unwrap();
    drop(pipe);
    let waited = sender.await.unwrap();
    assert_eq!(waited["end"]["kind"], "completed", "{waited}");
    assert_ne!(waited["session_id"], before["session_id"]);
    let active = cli(&home, &["sessions"]).await;
    assert_eq!(active.as_array().unwrap().len(), 1);
    assert_eq!(active[0]["id"], waited["session_id"]);
    daemon.stop().await;
}

#[tokio::test]
async fn archive_releases_the_name_but_keeps_history_addressable_by_id() {
    let service = hello_service().await;
    let mut daemon = Daemon::start(&service, "openai-compatible").await;
    let home = daemon.root.path();
    let waited = cli(home, &["send", "--wait", "hello"]).await;
    let id = waited["session_id"].as_str().unwrap();
    let inspection = cli(home, &["inspect"]).await;
    assert!(!command(home, &["archive"]).await.status.success());
    assert_eq!(cli(home, &["sessions"]).await[0]["id"], id);
    assert!(
        !command(home, &["send", "--session", "main/missing", "hello"])
            .await
            .status
            .success()
    );
    assert_eq!(
        cli(home, &["archive", "main"]).await["archived"]["sessions"][0]["id"],
        id
    );
    assert!(
        !command(home, &["send", "--session", id, "hello"])
            .await
            .status
            .success()
    );
    assert_eq!(cli(home, &["sessions"]).await, json!([]));
    let archived = cli(home, &["sessions", "--archived"]).await;
    let records: Vec<SessionRecord> = serde_json::from_value(archived).unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].id.to_string(), id);
    assert!(records[0].archived_at.is_some());
    let entries: Vec<Entry> =
        serde_json::from_value(cli(home, &["log", "--session", id]).await).unwrap();
    assert!(!entries.is_empty());
    assert_eq!(cli(home, &["inspect", "--session", id]).await, inspection);
    let by_name = command(home, &["log", "--session", "main"]).await;
    assert!(!by_name.status.success());
    assert!(String::from_utf8_lossy(&by_name.stderr).contains(id));
    daemon.connect().await.subscribe("main").await.unwrap();
    let active = cli(home, &["sessions"]).await;
    assert_eq!(active[0]["name"], "main");
    assert_ne!(active[0]["id"], id);
    let by_name = cli(home, &["log", "--session", "main"]).await;
    assert_eq!(by_name, json!([]));
    assert_eq!(
        cli(home, &["log", "--session", id]).await,
        serde_json::to_value(entries).unwrap()
    );
    daemon.stop().await;
}
