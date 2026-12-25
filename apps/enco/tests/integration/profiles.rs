#![expect(clippy::unwrap_used, reason = "test fixtures fail with context")]
use crate::{
    protocol::{Command, Output},
    support::*,
};
use enco_core::{ContentHash, EventId, Message, PlanItem, Role, SessionRecord};
use enco_kernel::Inspection;
use serde_json::json;
use wiremock::{Mock, MockServer, matchers::path};

async fn ask(daemon: &Daemon, session: &str) -> Inspection {
    let mut client = daemon.connect().await;
    client
        .request(Command::Subscribe {
            session: session.into(),
        })
        .await
        .unwrap();
    client
        .request(Command::Send {
            session: session.into(),
            text: "hello".into(),
            files: vec![],
            event_id: EventId::new(),
        })
        .await
        .unwrap();
    finish(&mut client).await;
    serde_json::from_value(
        daemon
            .connect()
            .await
            .request(Command::Inspect {
                session: session.into(),
                attempt_id: None,
            })
            .await
            .unwrap(),
    )
    .unwrap()
}

fn system(inspection: &Inspection) -> String {
    inspection
        .request
        .messages
        .iter()
        .find(|message| message.role == Role::System)
        .unwrap()
        .joined_text()
}

#[tokio::test]
async fn profile_instructions_change_only_when_registered_and_keep_their_sources() {
    let server = MockServer::start().await;
    embeddings(&server).await;
    Mock::given(path("/chat/completions"))
        .respond_with(response(
            json!({"role": "assistant", "content": "done"}),
            "stop",
        ))
        .mount(&server)
        .await;
    let (one, two) = (
        "Default instructions, version one",
        "Default instructions, version two",
    );
    let mut daemon = Daemon::start_config_with(
        &Daemon::config(&server, "openai-compatible"),
        &[("profiles/default.md", one)],
    )
    .await;
    let file = daemon.root.path().join("profiles/default.md");
    let sourced = |inspection: &Inspection, text: &str| {
        inspection.plan.items.iter().any(|item| {
            matches!(item, PlanItem::Message { sources, .. }
                if sources.iter().any(|source| source.id == "instructions:profiles/default.md"
                    && source.hash == ContentHash::of(text.as_bytes())))
        })
    };
    let first = ask(&daemon, "main").await;
    assert!(system(&first).contains(one));
    assert!(sourced(&first, one));
    std::fs::write(&file, two).unwrap();
    let unregistered = ask(&daemon, "main").await;
    assert!(system(&unregistered).contains(one));
    assert!(!system(&unregistered).contains(two));
    assert!(sourced(&unregistered, one));
    apply(&daemon).await;
    let changed = ask(&daemon, "main").await;
    assert!(system(&changed).contains(two));
    assert!(!system(&changed).contains(one));
    assert!(sourced(&changed, two));
    std::fs::remove_file(&file).unwrap();
    apply(&daemon).await;
    let removed = ask(&daemon, "main").await;
    assert!(!system(&removed).contains(two));
    assert!(
        !removed
            .plan
            .items
            .iter()
            .any(|item| matches!(item, PlanItem::Message { sources, .. }
                if sources.iter().any(|source| source.id == "instructions:profiles/default.md")))
    );
    daemon.stop().await;
}

async fn apply(daemon: &Daemon) {
    daemon
        .connect()
        .await
        .request(Command::Apply {
            output: Output::Json,
            reason: None,
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn working_dir_cli_absolutizes_without_requiring_the_directory_to_exist() {
    let server = MockServer::start().await;
    embeddings(&server).await;
    Mock::given(path("/chat/completions"))
        .respond_with(response(
            json!({"role": "assistant", "content": "done"}),
            "stop",
        ))
        .mount(&server)
        .await;
    let mut daemon = Daemon::start(&server, "openai-compatible").await;
    ask(&daemon, "main").await;
    let home = daemon.root.path();
    let output = tokio::process::Command::new(env!("CARGO_BIN_EXE_enco"))
        .args(["working-dir", "main", "future-project"])
        .env("ENCO_HOME", home)
        .current_dir(home)
        .output()
        .await
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let directory = std::fs::canonicalize(home).unwrap().join("future-project");
    assert!(!directory.exists());
    let sessions: Vec<SessionRecord> = serde_json::from_value(
        daemon
            .connect()
            .await
            .request(Command::Sessions { archived: false })
            .await
            .unwrap(),
    )
    .unwrap();
    let main = sessions
        .iter()
        .find(|session| session.name.as_str() == "main")
        .unwrap();
    assert_eq!(main.working_dir.path(), directory);
    let inspection = ask(&daemon, "main").await;
    let messages = inspection.request.messages.iter();
    let told: String = messages.map(Message::joined_text).collect();
    assert!(told.contains(directory.to_str().unwrap()));
    daemon.stop().await;
}
