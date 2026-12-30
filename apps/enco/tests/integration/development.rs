#![expect(clippy::unwrap_used, reason = "test failures retain their context")]
mod acceptance;
use crate::protocol;
mod documents;
mod manual;
mod sdk;
use crate::support;

use enco_core::{
    CallId, CodeRef, Entry, EntryBody, EventId, Health, Outcome, PluginId, PluginSettings,
    SessionId, SessionRef, Settlement, StoredOutcome, code,
};
use enco_host::FullNodeStore;
use enco_kernel::{CallContext, Runtime, Store};
use enco_wasm::WasmRuntime;
use protocol::{Command, FullNodeCommand};
use serde_json::{Value, json};
use std::{path::Path, sync::Arc, time::Duration};
use support::{
    Daemon, embeddings, finish, response, running_activation, running_code, tool_message,
};
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;
use tracing::instrument::WithSubscriber;
use tracing_subscriber::{Layer, layer::SubscriberExt};
use wiremock::{Mock, MockServer, ResponseTemplate, matchers::path};

/// Observe the guests' own entry markers before cancelling their CPU-bound calls.
struct Entered(Arc<Semaphore>);
impl<S: tracing::Subscriber> Layer<S> for Entered {
    fn on_event(&self, event: &tracing::Event<'_>, _: tracing_subscriber::layer::Context<'_, S>) {
        if event.metadata().target() == "plugin" {
            self.0.add_permits(1);
        }
    }
}

/// Loading runs `describe` first, so the epoch clock has gone idle before the calls start; it
/// keeps ticking for the call still running after the other is cancelled.
#[tokio::test]
async fn cancelling_source_built_computing_plugin_calls_settles_each_unknown_and_joins() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let server = MockServer::start().await;
    std::fs::write(
        home.join("config.toml"),
        Daemon::config(&server, "openai-compatible"),
    )
    .unwrap();
    std::fs::create_dir(home.join(".data")).unwrap();
    support::link_cargo_caches(home, "spin");
    support::copy_directory(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/test-fixture"),
        &home.join("plugins/fixture"),
    );
    support::initialize(root.path()).await;
    let mut daemon = Daemon::start_home(root).await;
    let status = daemon
        .connect()
        .await
        .request(Command::Status {
            output: protocol::Output::Json,
        })
        .await
        .unwrap();
    let artifact = running_activation(&status["plugins"]["fixture"])["artifact"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let home = daemon.root.path().to_owned();
    daemon.stop().await;
    let store = support::open_store(&home.join(".data"), home.join("workspace")).await;
    let bytes = store.artifact(&artifact).await.unwrap();
    let runtime = crate::support::runtime(&[]);
    let tools = runtime
        .load(&bytes, &PluginSettings::default())
        .await
        .unwrap()
        .tools
        .unwrap();
    let spec = tools
        .specs
        .iter()
        .find(|spec| spec.name == "fixture_spin")
        .unwrap()
        .clone();
    let entered = Arc::new(Semaphore::new(0));
    let node = store.node().id;
    let calls: Vec<_> = (0..2)
        .map(|_| {
            let cancel = CancellationToken::new();
            let context = CallContext {
                session: SessionRef {
                    id: SessionId::new(),
                    name: "main".parse().unwrap(),
                },
                node: None,
                working_dir: enco_core::WorkingDir::new(node, home.join("workspace")).unwrap(),
                environment: Arc::default(),
                call: CallId::new(),
                cancel: cancel.clone(),
                result_budget: 1024,
            };
            let (adapter, spec) = (tools.adapter.clone(), spec.clone());
            let invoked = tokio::spawn(
                async move { adapter.call(context, &spec, Default::default()).await }
                    .with_subscriber(tracing_subscriber::registry().with(Entered(entered.clone()))),
            );
            (cancel, invoked)
        })
        .collect();
    tokio::time::timeout(Duration::from_secs(8), entered.acquire_many(2))
        .await
        .unwrap()
        .unwrap()
        .forget();
    for (cancel, invoked) in calls {
        cancel.cancel();
        let outcome = tokio::time::timeout(Duration::from_secs(8), invoked)
            .await
            .unwrap()
            .unwrap();
        assert!(matches!(outcome, Outcome::Unknown { failure } if failure.code == code::CANCELLED));
    }
}

async fn apply(daemon: &Daemon) -> Value {
    daemon
        .connect()
        .await
        .request(FullNodeCommand::Apply {
            output: protocol::Output::Json,
            reason: None,
        })
        .await
        .unwrap()
}

fn write_config(daemon: &Daemon, document: &Value) {
    std::fs::write(
        daemon.root.path().join("config.toml"),
        toml::to_string(document).unwrap(),
    )
    .unwrap();
}

const REGISTER: &str = "register changes";
const RENAME: &str = "rename alpha to beta";
const HISTORY: &str = "review the unregistered files";

async fn echo_service() -> MockServer {
    let server = MockServer::start().await;
    embeddings(&server).await;
    Mock::given(path("/chat/completions"))
        .respond_with(echo_reply)
        .mount(&server)
        .await;
    server
}

fn echo_reply(request: &wiremock::Request) -> ResponseTemplate {
    let body: Value = serde_json::from_slice(&request.body).unwrap();
    let messages = body["messages"].as_array().unwrap();
    if messages.iter().any(|message| message["role"] == "tool") {
        return response(json!({"role": "assistant", "content": "done"}), "stop");
    }
    if messages
        .iter()
        .any(|message| message["content"] == REGISTER)
    {
        return response(
            tool_message(
                "apply",
                "self_apply",
                json!({"reason":"Register source and configuration"}),
            ),
            "tool_calls",
        );
    }
    for (prompt, tool, arguments) in [
        (
            RENAME,
            "plugin_rename",
            json!({"name":"alpha", "to":"beta", "reason":"Give the plugin its new name"}),
        ),
        (HISTORY, "self_history", json!({"to":"home"})),
    ] {
        if messages.iter().any(|message| message["content"] == prompt) {
            return response(tool_message(tool, tool, arguments), "tool_calls");
        }
    }
    let call = |id: &str, name: &str| tool_message(id, name, json!({}))["tool_calls"][0].clone();
    let mut calls: Vec<_> = (0..enco_kernel::TRIAL_CALLS)
        .map(|index| call(&format!("echo-{index}"), "alpha_echo"))
        .collect();
    calls.push(call("status", "self_status"));
    let message = json!({"role": "assistant", "content": null, "tool_calls": calls});
    response(message, "tool_calls")
}

async fn tool_results(daemon: &Daemon, text: &str) -> Vec<Entry> {
    let session = format!("tools-{}", SessionId::new());
    let mut client = daemon.connect().await;
    client.subscribe(&session).await.unwrap();
    client
        .request(FullNodeCommand::Send {
            files: Vec::new(),
            session: session.clone(),
            text: text.into(),
            event_id: EventId::new(),
            subscribe: false,
        })
        .await
        .unwrap();
    finish(&mut client).await
}

async fn use_source(daemon: &Daemon) -> Value {
    let entries = tool_results(daemon, "exercise the plugin and inspect the node").await;
    assert_eq!(
        entries
            .iter()
            .filter(|entry| matches!(
                entry.body,
                EntryBody::ToolCallSettled {
                    result: StoredOutcome {
                        outcome: Settlement::Ok,
                        ..
                    },
                    ..
                }
            ))
            .count(),
        enco_kernel::TRIAL_CALLS as usize + 1
    );
    let status = daemon
        .connect()
        .await
        .request(Command::Status {
            output: protocol::Output::Json,
        })
        .await
        .unwrap();
    assert_eq!(
        running_activation(&status["plugins"]["alpha"])["health"],
        json!(Health::Healthy)
    );
    status
}

const EMPTY_CHECK: &str = r#"if config != "{}""#;
const LABEL_CHECK: &str = r##"if config != "{}" && config != r#"{"label":"value"}"#"##;
const EMPTY_SCHEMA: &str = r#"{"type":"object","additionalProperties":false}"#;
const LABEL_SCHEMA: &str =
    r#"{"type":"object","properties":{"label":{"type":"string"}},"additionalProperties":false}"#;
/// Owner text around the generated region, which registration must preserve.
const OWNER_README: &str = concat!(
    "Owner introduction\n",
    "<!-- enco:generated:begin -->\n<!-- enco:generated:end -->\n",
    "Owner examples\n"
);

fn write_owner_files(home: &Path) -> Vec<u8> {
    let config_path = home.join("config.toml");
    let config_bytes = format!(
        "# Owner configuration notes\n{}",
        std::fs::read_to_string(&config_path).unwrap()
    )
    .into_bytes();
    std::fs::write(&config_path, &config_bytes).unwrap();
    std::fs::create_dir_all(home.join("plugins/alpha/target")).unwrap();
    std::fs::write(home.join("plugins/alpha/target/owner-cache"), b"keep").unwrap();
    std::fs::write(home.join("plugins/alpha/.git"), b"owner metadata").unwrap();
    config_bytes
}

#[tokio::test]
async fn joint_source_and_configuration_restore_reuses_the_retained_artifact() {
    let service = echo_service().await;
    let mut daemon = Daemon::start(&service, "openai-compatible").await;
    let home = daemon.root.path().to_path_buf();
    support::link_cargo_caches(&home, "alpha");
    daemon
        .connect()
        .await
        .request(FullNodeCommand::PluginScaffold {
            name: "alpha".parse().unwrap(),
        })
        .await
        .unwrap();
    let source = home.join("plugins/alpha/src/lib.rs");
    let original = std::fs::read_to_string(&source).unwrap();
    let code = original
        .replace(EMPTY_CHECK, LABEL_CHECK)
        .replace(EMPTY_SCHEMA, LABEL_SCHEMA);
    std::fs::write(&source, &code).unwrap();
    let readme = home.join("plugins/alpha/README.md");
    std::fs::write(&readme, OWNER_README).unwrap();
    let mut document: Value =
        toml::from_str(&Daemon::config(&service, "openai-compatible")).unwrap();
    document["plugin"] = json!({"alpha": {"config": {"label": "value"}}});
    write_config(&daemon, &document);
    let config_bytes = write_owner_files(&home);
    support::compile_plugin(&home, "alpha");
    let first = acceptance::register_with_agent(&daemon).await;
    let (first_code, first_alpha) = running_alpha(&daemon, &first).await;
    let registration = serde_json::from_value(first["id"].clone()).unwrap();
    check_readme(&readme);
    check_build_rejection(&daemon, &document).await;
    std::fs::write(&source, code.replace("label", "caption")).unwrap();
    document["plugin"]["alpha"]["config"] = json!({"caption": "value"});
    write_config(&daemon, &document);
    let second = apply(&daemon).await;
    assert!(second["registered"]["registration"]["configuration"].is_object());
    assert_ne!(
        registered_plugin(&second).1["code"]["artifact"],
        first_code["source"]["artifact"]
    );
    daemon
        .connect()
        .await
        .request(FullNodeCommand::Rewind {
            output: protocol::Output::Json,
            arguments: enco_host::development::RewindArguments {
                registration,
                paths: None,
                overwrite: false,
            },
        })
        .await
        .unwrap();
    assert_eq!(
        std::fs::read(home.join("config.toml")).unwrap(),
        config_bytes
    );
    assert_eq!(
        std::fs::read(home.join("plugins/alpha/target/owner-cache")).unwrap(),
        b"keep"
    );
    assert_eq!(
        std::fs::read(home.join("plugins/alpha/.git")).unwrap(),
        b"owner metadata"
    );
    daemon.stop().await;
    daemon.restart_without(&["PATH"]).await;
    let restored = apply(&daemon).await;
    assert_eq!(restored["builds"][0]["reused"], true);
    let (plugin, restored_code) = registered_plugin(&restored);
    assert_eq!(
        restored_code["code"]["artifact"],
        first_code["source"]["artifact"]
    );
    assert_eq!(plugin, first_alpha.plugin);
    assert_eq!(
        restored_code["settings"]["config"],
        json!({"label":"value"})
    );
    let status = use_source(&daemon).await;
    assert_eq!(status["configuration"]["home"]["state"], "registered");
    assert_eq!(
        status["plugins"]["alpha"]["home"]["code"]["state"],
        "registered"
    );
    assert_eq!(
        status["plugins"]["alpha"]["running"]["differences"],
        json!([])
    );
    check_rollback_does_not_replay_intent(&daemon).await;
    check_rename(&mut daemon, &json!(first_alpha.plugin)).await;
    daemon.stop().await;
}

/// The one plugin an apply changed, with what the registration it made did to it.
fn registered_plugin(applied: &Value) -> (PluginId, &Value) {
    let plugins = &applied["registered"]["registration"]["plugins"];
    let mut plugins = plugins.as_object().unwrap().iter();
    let (plugin, change) = plugins.next().unwrap();
    assert!(plugins.next().is_none());
    (serde_json::from_value(json!(plugin)).unwrap(), change)
}

/// What alpha runs after `registration`, which chose its directory: the activation, and the code
/// named with its plugin.
async fn running_alpha(daemon: &Daemon, registration: &Value) -> (Value, CodeRef) {
    let status = use_source(daemon).await;
    let alpha = &status["plugins"]["alpha"];
    let code = running_code(alpha);
    assert!(
        registration["changes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|change| change["name"] == "alpha"
                && change["code"]["kind"] == "directory"
                && change["here"]["active"] == true)
    );
    assert_eq!(
        json!(code.code),
        json!({"kind": "generation", "registration": registration["id"], "factory": null})
    );
    (running_activation(alpha).clone(), code)
}

fn check_readme(readme: &Path) {
    let generated = std::fs::read_to_string(readme).unwrap();
    assert!(
        generated.starts_with("Owner introduction\n") && generated.ends_with("\nOwner examples\n")
    );
    assert!(
        generated.contains("alpha_echo") && generated.contains("Return the given text unchanged.")
    );
}

async fn check_rollback_does_not_replay_intent(daemon: &Daemon) {
    let mut client = daemon.connect().await;
    client.request(FullNodeCommand::Rollback {}).await.unwrap();
    let before = client
        .request(Command::Status {
            output: protocol::Output::Json,
        })
        .await
        .unwrap();
    assert!(apply(daemon).await["registered"].is_null());
    let after = client
        .request(Command::Status {
            output: protocol::Output::Json,
        })
        .await
        .unwrap();
    assert_eq!(
        after["configuration"]["running"],
        before["configuration"]["running"]
    );
    assert_eq!(after["plugins"], before["plugins"]);
}

async fn check_rename(daemon: &mut Daemon, identity: &Value) {
    let status = async |daemon: &Daemon| {
        let mut client = daemon.connect().await;
        let output = protocol::Output::Json;
        client.request(Command::Status { output }).await.unwrap()
    };
    let before = status(daemon).await;
    let source = daemon.root.path().join("plugins/alpha/src/lib.rs");
    let accepted = std::fs::read_to_string(&source).unwrap();
    std::fs::write(
        &source,
        format!("{accepted}\n// Unregistered owner notes.\n"),
    )
    .unwrap();
    let renamed = tool_results(daemon, RENAME).await;
    assert!(renamed.iter().any(|entry| matches!(
        &entry.body,
        EntryBody::ToolCallSettled {
            result: StoredOutcome {
                outcome: Settlement::Ok,
                ..
            },
            ..
        }
    )));
    let history = tool_results(daemon, HISTORY).await;
    assert!(history.iter().any(|entry| matches!(&entry.body, EntryBody::ToolCallSettled { result: StoredOutcome { outcome: Settlement::Ok, content, .. }, .. } if content.contains("plugins/beta/src/lib.rs") && content.contains("Unregistered owner notes"))));
    let status = status(daemon).await;
    assert_eq!(
        status["recent_registrations"][0]["initiator"]["kind"],
        "agent"
    );
    assert_eq!(
        status["recent_registrations"][0]["initiator"]["reason"],
        "Give the plugin its new name"
    );
    assert!(
        status["recent_registrations"][0]["changes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|change| change["kind"] == "renamed"
                && change["name"] == "beta"
                && change["from"] == "alpha")
    );
    assert_eq!(&status["plugins"]["beta"]["running"]["id"], identity);
    assert_eq!(
        running_code(&status["plugins"]["beta"]),
        running_code(&before["plugins"]["alpha"])
    );
    let config = std::fs::read_to_string(daemon.root.path().join("config.toml")).unwrap();
    let config: Value = toml::from_str(&config).unwrap();
    assert_eq!(config["plugin"]["beta"]["config"], json!({"label":"value"}));
    assert_eq!(status["configuration"]["home"]["state"], "registered");
    assert_eq!(
        status["plugins"]["beta"]["home"]["code"],
        json!({"state": "modified", "meaning": "unknown"})
    );
    assert!(
        std::fs::read_to_string(daemon.root.path().join("plugins/beta/src/lib.rs"))
            .unwrap()
            .contains("Unregistered owner notes")
    );
    check_home_moves_do_not_rename_registered_plugin(daemon).await;
}

async fn check_home_moves_do_not_rename_registered_plugin(daemon: &mut Daemon) {
    std::fs::rename(
        daemon.root.path().join("plugins/beta"),
        daemon.root.path().join("plugins/alpha"),
    )
    .unwrap();
    daemon.stop().await;
    daemon.restart().await;
    let restarted = daemon
        .connect()
        .await
        .request(Command::Status {
            output: protocol::Output::Json,
        })
        .await
        .unwrap();
    assert_eq!(
        restarted["plugins"]["beta"]["running"]["running"]["name"],
        "beta"
    );
    std::fs::rename(
        daemon.root.path().join("plugins/alpha"),
        daemon.root.path().join("plugins/beta"),
    )
    .unwrap();
    std::fs::rename(
        daemon.root.path().join("plugins/beta"),
        daemon.root.path().join("plugins/gamma"),
    )
    .unwrap();
    let error = daemon
        .connect()
        .await
        .request(FullNodeCommand::Apply {
            output: protocol::Output::Json,
            reason: None,
        })
        .await
        .unwrap_err();
    assert!(error.to_string().contains("plugin_rename"));
}

#[tokio::test]
async fn first_start_registers_a_source_provider_with_the_configuration_that_uses_it() {
    let server = MockServer::start().await;
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join(".data")).unwrap();
    support::link_cargo_caches(root.path(), "provider");
    support::copy_plugin("openai-compatible", root.path());
    std::fs::rename(
        root.path().join("plugins/openai-compatible"),
        root.path().join("plugins/local"),
    )
    .unwrap();
    let mut document: Value = toml::from_str(&Daemon::config(&server, "local")).unwrap();
    document["endpoint"]["embed"]["plugin"] = "local".into();
    std::fs::write(
        root.path().join("config.toml"),
        toml::to_string(&document).unwrap(),
    )
    .unwrap();
    support::initialize(root.path()).await;
    let mut daemon = Daemon::start_home(root).await;
    let status = daemon
        .connect()
        .await
        .request(Command::Status {
            output: protocol::Output::Json,
        })
        .await
        .unwrap();
    let running = running_activation(&status["plugins"]["local"]);
    assert_eq!(running["source"]["kind"], "directory");
    assert_eq!(status["recent_registrations"].as_array().unwrap().len(), 1);
    assert_eq!(
        running["reference"]["registration"],
        status["configuration"]["running"]
    );
    assert!(
        status["configuration"]["unserved_uses"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    check_references_follow_and_keep_the_provider(&daemon).await;
    assert!(server.received_requests().await.unwrap().is_empty());
    daemon.stop().await;
}

/// The endpoints follow the provider when it is renamed, and keep it from being removed.
async fn check_references_follow_and_keep_the_provider(daemon: &Daemon) {
    let renamed = daemon
        .connect()
        .await
        .request(FullNodeCommand::PluginRename {
            output: protocol::Output::Json,
            name: "local".parse().unwrap(),
            to: "renamed".parse().unwrap(),
            reason: None,
        })
        .await
        .unwrap();
    let document = &renamed["registration"]["configuration"]["document"];
    for endpoint in ["chat", "embed"] {
        assert_eq!(document["endpoint"][endpoint]["plugin"], "renamed");
    }
    let registered = daemon
        .connect()
        .await
        .request(Command::Status {
            output: protocol::Output::Json,
        })
        .await
        .unwrap();
    std::fs::remove_dir_all(daemon.root.path().join("plugins/renamed")).unwrap();
    let error = daemon
        .connect()
        .await
        .request(FullNodeCommand::Apply {
            output: protocol::Output::Json,
            reason: None,
        })
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("[endpoint.chat]"), "{error}");
    let rejected = daemon
        .connect()
        .await
        .request(Command::Status {
            output: protocol::Output::Json,
        })
        .await
        .unwrap();
    assert_eq!(
        rejected["recent_registrations"],
        registered["recent_registrations"]
    );
    assert_eq!(
        rejected["plugins"]["renamed"]["running"],
        registered["plugins"]["renamed"]["running"]
    );
}

async fn check_build_rejection(daemon: &Daemon, document: &Value) {
    let home = daemon.root.path();
    let before = daemon
        .connect()
        .await
        .request(Command::Status {
            output: protocol::Output::Json,
        })
        .await
        .unwrap();
    daemon
        .connect()
        .await
        .request(FullNodeCommand::PluginScaffold {
            name: "broken".parse().unwrap(),
        })
        .await
        .unwrap();
    std::fs::write(
        home.join("plugins/broken/src/lib.rs"),
        "fn broken() { ??? }",
    )
    .unwrap();
    let mut changed = document.clone();
    changed["owner"]["timezone"] = "Europe/Paris".into();
    write_config(daemon, &changed);
    let error = daemon
        .connect()
        .await
        .request(FullNodeCommand::Apply {
            output: protocol::Output::Json,
            reason: None,
        })
        .await
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("broken") && error.contains("src/lib.rs:"),
        "{error}"
    );
    let full = error
        .lines()
        .find_map(|line| line.strip_prefix("Full log: "))
        .unwrap()
        .trim_matches('`');
    assert!(Path::new(full).starts_with(home.join(".data/target")));
    assert!(std::fs::read_to_string(full).unwrap().contains("error"));
    let after = daemon
        .connect()
        .await
        .request(Command::Status {
            output: protocol::Output::Json,
        })
        .await
        .unwrap();
    assert_eq!(
        after["recent_registrations"],
        before["recent_registrations"]
    );
    assert_eq!(
        after["configuration"]["running"],
        before["configuration"]["running"]
    );
    std::fs::remove_dir_all(home.join("plugins/broken")).unwrap();
    write_config(daemon, document);
}
