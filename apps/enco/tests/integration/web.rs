#![expect(clippy::unwrap_used, reason = "test helpers fail by panicking")]
use crate::protocol;
use crate::support;

use enco_core::*;
use enco_kernel::{Inspection, Runtime};
use protocol::{Command, FullNodeCommand};
use serde_json::{Value, json};
use support::*;
use wiremock::{Mock, MockServer, ResponseTemplate, matchers::path};

struct Services {
    model: MockServer,
    jina: MockServer,
    exa: MockServer,
    tinyfish: MockServer,
}

impl Services {
    async fn new() -> Self {
        let model = MockServer::start().await;
        embeddings(&model).await;
        Self {
            model,
            jina: MockServer::start().await,
            exa: MockServer::start().await,
            tinyfish: MockServer::start().await,
        }
    }

    fn document(&self, engines: &[&str]) -> Value {
        let mut document: Value =
            toml::from_str(&Daemon::config(&self.model, "openai-compatible")).unwrap();
        document["endpoint"]["chat"]
            .as_object_mut()
            .unwrap()
            .remove("secret");
        let mut secrets = json!({});
        if engines.contains(&"exa") {
            secrets["exa"] = "ENCO_TEST_API_KEY".into();
        }
        if engines.contains(&"tinyfish") {
            secrets["tinyfish"] = "ENCO_TEST_SECOND_API_KEY".into();
        }
        document["plugin"] = json!({"web": {"config": {"search": engines, "urls": {"jina": self.jina.uri(), "exa": self.exa.uri(), "tinyfish": self.tinyfish.uri()}}, "secrets": secrets}});
        document
    }

    async fn pages(&self) {
        Mock::given(path("/https://news.test/story"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(
                    json!({"data": {"httpStatus": 403, "content": "Access denied"}}),
                ),
            )
            .mount(&self.jina)
            .await;
        Mock::given(path("/contents")).respond_with(ResponseTemplate::new(200).set_body_json(json!({"results": [{"url":"https://news.test/story", "text":"The page says 42. enco-test-secret enco-second-test-secret"}], "statuses": [{"status":"success"}]}))).mount(&self.exa).await;
        Mock::given(path("/search")).respond_with(ResponseTemplate::new(200).set_body_json(json!({"results": [{"title":"News", "url":"https://news.test/story", "publishedDate":"2026-10-01", "highlights":["A source-backed answer"]}]}))).mount(&self.exa).await;
        Mock::given(path("/")).respond_with(ResponseTemplate::new(200).set_body_json(json!({"results": [{"title":"News", "url":"https://news.test/story", "snippet":"Another source-backed answer"}]}))).mount(&self.tinyfish).await;
    }
}

async fn send(daemon: &Daemon) -> Vec<Entry> {
    let mut client = daemon.connect().await;
    client.subscribe("main").await.unwrap();
    client
        .request(FullNodeCommand::Send {
            files: Vec::new(),
            session: "main".into(),
            event_id: EventId::new(),
            text: "read the news".into(),
            subscribe: false,
        })
        .await
        .unwrap();
    finish(&mut client).await
}

async fn node_status(daemon: &Daemon) -> Value {
    daemon
        .connect()
        .await
        .request(Command::Status {
            output: protocol::Output::Json,
        })
        .await
        .unwrap()
}

async fn web_status(daemon: &Daemon) -> Value {
    running_activation(&node_status(daemon).await["plugins"]["web"]).clone()
}

#[tokio::test]
async fn wasm_tools_are_offered_as_declared_use_origin_bound_credentials_and_report_fetch_fallback()
{
    let services = Services::new().await;
    services.pages().await;
    Mock::given(path("/chat/completions")).respond_with(|request: &wiremock::Request| {
        let body: Value = serde_json::from_slice(&request.body).unwrap();
        if body["messages"].as_array().unwrap().iter().any(|message| message["role"] == "tool") {
            return response(json!({"role":"assistant", "content":"done"}), "stop");
        }
        let calls = [
            tool_message("fetch", "web_fetch", json!({"url":"https://news.test/story"})),
            tool_message("exa", "web_search", json!({"query":"recent news", "engine":"exa", "limit":3, "since":"2026-10-01"})),
            tool_message("tinyfish", "web_search", json!({"query":"recent news", "engine":"tinyfish", "limit":2, "since":"2026-10-01"})),
        ].into_iter().map(|message| message["tool_calls"][0].clone()).collect::<Vec<_>>();
        response(json!({"role":"assistant", "content":null, "tool_calls":calls}), "tool_calls")
    }).mount(&services.model).await;
    let document = services.document(&["exa", "tinyfish"]);
    let mut daemon = Daemon::start_config(&toml::to_string(&document).unwrap()).await;
    let code = Executor::Local {
        code: ToolCode::Plugin(running_code(&node_status(&daemon).await["plugins"]["web"])),
    };
    let log = send(&daemon).await;
    assert_eq!(log.iter().filter(|entry| matches!(&entry.body, EntryBody::ToolCallStarted { executor, .. } if *executor == code)).count(), 3);
    let results: Vec<_> = log
        .iter()
        .filter_map(|entry| match &entry.body {
            EntryBody::ToolCallSettled {
                result:
                    StoredOutcome {
                        content,
                        outcome: Settlement::Ok,
                        ..
                    },
                ..
            } => Some(content),
            _ => None,
        })
        .collect();
    assert_eq!(results.len(), 3);
    assert!(
        results[0].starts_with("Source: Exa")
            && results[0].contains("Jina Reader failed: page returned HTTP 403")
    );
    assert!(
        results[0].contains("[redacted:ENCO_TEST_API_KEY]")
            && results[0].contains("[redacted:ENCO_TEST_SECOND_API_KEY]")
    );
    let tinyfish: Value = serde_json::from_str(results[2]).unwrap();
    assert!(tinyfish["results"][0]["published"].is_null());
    let serialized = serde_json::to_string(&log).unwrap();
    assert!(
        !serialized.contains("enco-test-secret") && !serialized.contains("enco-second-test-secret")
    );
    for request in services.exa.received_requests().await.unwrap() {
        assert_eq!(request.headers["x-api-key"], "enco-test-secret");
    }
    for request in services.jina.received_requests().await.unwrap() {
        assert!(
            !request.headers.contains_key("x-api-key")
                && !request.headers.contains_key("authorization")
        );
    }
    let tinyfish = services.tinyfish.received_requests().await.unwrap();
    assert_eq!(tinyfish[0].headers["x-api-key"], "enco-second-test-secret");
    assert!(
        tinyfish[0]
            .url
            .query_pairs()
            .any(|(name, value)| name == "after_date" && value == "2026-10-01")
    );
    check_declared_definitions(&daemon, &document).await;
    daemon.stop().await;
}

async fn check_declared_definitions(daemon: &Daemon, document: &Value) {
    let settings: PluginSettings =
        serde_json::from_value(document["plugin"]["web"].clone()).unwrap();
    let expected = crate::support::runtime(&[])
        .load(include_bytes!(env!("ENCO_FACTORY_WEB")), &settings)
        .await
        .unwrap()
        .tools
        .unwrap()
        .specs
        .iter()
        .map(DisclosedTool::from)
        .collect::<Vec<_>>();
    let inspection: Inspection = serde_json::from_value(
        daemon
            .connect()
            .await
            .request(FullNodeCommand::Inspect {
                session: "main".into(),
                attempt_id: None,
            })
            .await
            .unwrap(),
    )
    .unwrap();
    let actual: Vec<_> = inspection
        .plan
        .tools
        .into_iter()
        .filter(|spec| spec.name.starts_with("web_"))
        .collect();
    assert_eq!(actual, expected);
    let search = actual
        .iter()
        .find(|spec| spec.name == "web_search")
        .unwrap();
    assert_eq!(
        search.input_schema["properties"]["engine"]["enum"],
        json!(["exa", "tinyfish"])
    );
}

/// Apply the home's `config.toml` as the owner does.
async fn apply(daemon: &Daemon, document: &Value) {
    std::fs::write(
        daemon.root.path().join("config.toml"),
        toml::to_string(document).unwrap(),
    )
    .unwrap();
    daemon
        .connect()
        .await
        .request(FullNodeCommand::Apply {
            output: protocol::Output::Json,
            reason: None,
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn a_missing_secret_leaves_the_plugin_unavailable_until_set_and_each_call_reads_the_latest() {
    let services = Services::new().await;
    services.pages().await;
    // Each Run searches once, then answers.
    Mock::given(path("/chat/completions"))
        .respond_with(|request: &wiremock::Request| {
            let body: Value = serde_json::from_slice(&request.body).unwrap();
            if body["messages"].as_array().unwrap().last().unwrap()["role"] == "tool" {
                return response(json!({"role":"assistant", "content":"done"}), "stop");
            }
            response(
                tool_message("exa", "web_search", json!({"query":"recent news"})),
                "tool_calls",
            )
        })
        .mount(&services.model)
        .await;
    let mut document = services.document(&[]);
    let mut daemon = Daemon::start_config(&toml::to_string(&document).unwrap()).await;
    document = services.document(&["exa"]);
    document["plugin"]["web"]["secrets"]["exa"] = "WEB_EXA_KEY".into();
    // The secret is not set: the registration stands all the same.
    apply(&daemon, &document).await;
    let status = daemon.status().await;
    let registration = status["registration"].clone();
    check_registered_web_settings(&daemon).await;
    let running = &status["plugins"]["web"]["running"]["running"];
    assert_eq!(running["state"], "unavailable");
    assert_eq!(
        running["causes"],
        json!([{"kind": "secret", "plugin": "web", "secret": "WEB_EXA_KEY"}])
    );
    // It is reported once, with the secret, and not again as a plugin that cannot run.
    let attention = status["needs_attention"].as_array().unwrap();
    assert!(attention.iter().any(|item| item["kind"] == "secret_missing"
        && item["secret"]["name"] == "WEB_EXA_KEY"
        && item["secret"]["readers"] == json!([{"kind": "plugin", "name": "web"}])));
    assert!(!attention.iter().any(|item| item["path"] == "plugins/web"));
    send(&daemon).await;
    let chats: Vec<Value> = services
        .model
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|request| request.url.path() == "/chat/completions")
        .map(|request| serde_json::from_slice(&request.body).unwrap())
        .collect();
    assert!(chats[0]["tools"].as_array().unwrap().iter().all(|tool| {
        !tool["function"]["name"]
            .as_str()
            .unwrap()
            .starts_with("web_")
    }));
    // The composer is told which secret the plugin lacks.
    assert!(chats[0]["messages"].to_string().contains("WEB_EXA_KEY"));

    // Set, then replaced: each tool call reads the value the secret has then.
    for value in ["first-value", "second-value"] {
        daemon.set_secret("WEB_EXA_KEY", value).await;
        send(&daemon).await;
        let searches = services.exa.received_requests().await.unwrap();
        assert_eq!(searches.last().unwrap().headers["x-api-key"], value);
    }
    daemon.remove_secret("WEB_EXA_KEY").await;
    let status = daemon.status().await;
    assert_eq!(
        status["plugins"]["web"]["running"]["running"]["state"],
        "unavailable"
    );
    assert_eq!(status["registration"], registration);
    daemon.stop().await;
}

async fn check_registered_web_settings(daemon: &Daemon) {
    let status = node_status(daemon).await;
    let changes = status["recent_registrations"][0]["changes"]
        .as_array()
        .unwrap();
    assert_eq!(changes.len(), 2);
    assert!(changes.iter().any(|change| change["kind"] == "settings"
        && change["name"] == "web"
        && change["here"]["active"] == true));
    assert!(
        changes
            .iter()
            .any(|change| change["kind"] == "configuration"
                && change["path"] == "config.toml"
                && change["sections"] == json!(["plugin.web"]))
    );
}

#[tokio::test]
async fn service_failures_settle_without_failing_the_tool_generation() {
    let services = Services::new().await;
    Mock::given(path("/https://news.test/story"))
        .respond_with(ResponseTemplate::new(503))
        .mount(&services.jina)
        .await;
    Mock::given(path("/chat/completions"))
        .respond_with(|request: &wiremock::Request| {
            let body: Value = serde_json::from_slice(&request.body).unwrap();
            if body["messages"]
                .as_array()
                .unwrap()
                .iter()
                .any(|message| message["role"] == "tool")
            {
                response(json!({"role":"assistant", "content":"unavailable"}), "stop")
            } else {
                response(
                    tool_message(
                        "fetch",
                        "web_fetch",
                        json!({"url":"https://news.test/story"}),
                    ),
                    "tool_calls",
                )
            }
        })
        .mount(&services.model)
        .await;
    let mut daemon = Daemon::start_config(&toml::to_string(&services.document(&[])).unwrap()).await;
    let before = web_status(&daemon).await;
    let log = send(&daemon).await;
    assert!(log.iter().any(|entry| matches!(&entry.body, EntryBody::ToolCallSettled { result: StoredOutcome { outcome: Settlement::Failed { failure }, .. }, .. } if failure.code == code::TOOL_FAILED && failure.message.contains("503"))));
    assert_eq!(web_status(&daemon).await, before);
    daemon.stop().await;
}

#[tokio::test]
#[ignore = "calls real web services; set EXA_KEY and TINYFISH_KEY explicitly"]
async fn one_reply_dispatches_three_real_web_calls_as_one_batch() {
    let model = MockServer::start().await;
    embeddings(&model).await;
    Mock::given(path("/chat/completions")).respond_with(|request: &wiremock::Request| {
        let body: Value = serde_json::from_slice(&request.body).unwrap();
        if body["messages"].as_array().unwrap().iter().any(|message| message["role"] == "tool") {
            return response(json!({"role":"assistant", "content":"done"}), "stop");
        }
        let calls = [
            tool_message("jina", "web_fetch", json!({"url":"https://example.com"})),
            tool_message("exa", "web_search", json!({"query":"Rust programming language official documentation", "engine":"exa", "limit":2})),
            tool_message("tinyfish", "web_search", json!({"query":"Rust programming language official documentation", "engine":"tinyfish", "limit":2})),
        ].into_iter().map(|message| message["tool_calls"][0].clone()).collect::<Vec<_>>();
        response(json!({"role":"assistant", "content":null, "tool_calls":calls}), "tool_calls")
    }).mount(&model).await;
    let mut document: Value = toml::from_str(&Daemon::config(&model, "openai-compatible")).unwrap();
    document["plugin"] = json!({"web": {"config": {"search": ["exa", "tinyfish"]}, "secrets": {"exa":"EXA_KEY", "tinyfish":"TINYFISH_KEY"}}});
    let mut daemon = Daemon::start_config(&toml::to_string(&document).unwrap()).await;
    let began = std::time::Instant::now();
    let log = send(&daemon).await;
    println!(
        "one reply, three real web calls: {:.2}s",
        began.elapsed().as_secs_f64()
    );
    let facts: Vec<_> = log
        .iter()
        .filter(|entry| {
            matches!(
                entry.body,
                EntryBody::ToolCallStarted { .. } | EntryBody::ToolCallSettled { .. }
            )
        })
        .collect();
    assert_eq!(facts.len(), 6);
    assert!(
        facts[..3]
            .iter()
            .all(|entry| matches!(entry.body, EntryBody::ToolCallStarted { .. }))
    );
    assert!(facts[3..].iter().all(|entry| matches!(
        entry.body,
        EntryBody::ToolCallSettled {
            result: StoredOutcome {
                outcome: Settlement::Ok,
                ..
            },
            ..
        }
    )));
    daemon.stop().await;
}

async fn propose(model: &MockServer, message: Value) {
    Mock::given(path("/chat/completions"))
        .respond_with(move |request: &wiremock::Request| {
            let body: Value = serde_json::from_slice(&request.body).unwrap();
            if body["messages"]
                .as_array()
                .unwrap()
                .iter()
                .any(|message| message["role"] == "tool")
            {
                response(json!({"role":"assistant", "content":"done"}), "stop")
            } else {
                response(message.clone(), "tool_calls")
            }
        })
        .mount(model)
        .await;
}

/// Code alone loads without the owner's secret mapping, so a build can describe a plugin whose
/// credential is required; registration, which accepts code and settings together, rejects it
/// while the mapping is missing.
#[tokio::test]
async fn an_unmapped_required_credential_is_rejected_by_registration_not_by_loading() {
    let services = Services::new().await;
    let mut document = services.document(&["exa"]);
    document["plugin"]["web"]["secrets"] = json!({});
    let settings = PluginSettings {
        config: document["plugin"]["web"]["config"].clone(),
        secrets: Default::default(),
    };
    crate::support::runtime(&[])
        .load(include_bytes!(env!("ENCO_FACTORY_WEB")), &settings)
        .await
        .unwrap();
    let mut daemon = Daemon::start_config(&toml::to_string(&services.document(&[])).unwrap()).await;
    std::fs::write(
        daemon.root.path().join("config.toml"),
        toml::to_string(&document).unwrap(),
    )
    .unwrap();
    let rejected = daemon
        .connect()
        .await
        .request(FullNodeCommand::Apply {
            output: protocol::Output::Json,
            reason: None,
        })
        .await;
    assert!(
        rejected
            .unwrap_err()
            .to_string()
            .contains("required credential exa has no secret mapping")
    );
    daemon.stop().await;
}

#[tokio::test]
async fn malformed_jina_content_does_not_trigger_exa_fallback() {
    let services = Services::new().await;
    Mock::given(path("/https://news.test/story"))
        .respond_with(ResponseTemplate::new(200).set_body_string("<html>not JSON</html>"))
        .mount(&services.jina)
        .await;
    propose(
        &services.model,
        tool_message(
            "fetch",
            "web_fetch",
            json!({"url":"https://news.test/story"}),
        ),
    )
    .await;
    let mut daemon =
        Daemon::start_config(&toml::to_string(&services.document(&["exa"])).unwrap()).await;
    let log = send(&daemon).await;
    assert!(log.iter().any(|entry| matches!(&entry.body, EntryBody::ToolCallSettled { result: StoredOutcome { outcome: Settlement::Failed { failure }, .. }, .. } if failure.message.contains("response is not JSON"))));
    assert!(services.exa.received_requests().await.unwrap().is_empty());
    daemon.stop().await;
}
