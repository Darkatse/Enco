#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test setup fails the test with the original context"
)]

use serde_json::{Value, json};
use std::{
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Output,
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
    },
};
use tokio::process::Command;
use wiremock::{Mock, MockServer, ResponseTemplate, matchers::path};

/// Reads the mail, and leaves a process in the background.
const MAIL_COMMAND: &str = "sleep 600 > /dev/null 2>&1 & echo $! > left.pid; mail";

struct Evaluation {
    root: PathBuf,
    enco: PathBuf,
    judge: MockServer,
    verdict: Arc<AtomicU8>,
    model: MockServer,
}

impl Evaluation {
    async fn new() -> Self {
        let enco = std::env::var_os("ENCO_BIN")
            .map(PathBuf::from)
            .expect("set ENCO_BIN to the built enco binary");
        let root = std::env::temp_dir().join(format!("enco-check-{}", ulid::Ulid::generate()));
        // The evaluator compiles through a wrapper that only its own PATH has, as with kache; a
        // trial that borrowed this configuration could not build.
        let wrapper = root.join("bin/evaluation-rustc-wrapper");
        write(&wrapper, "#!/bin/sh\nexec \"$@\"\n");
        std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
        let cargo_home = root.join("cargo");
        write(
            &cargo_home.join("config.toml"),
            "[build]\nrustc-wrapper = \"evaluation-rustc-wrapper\"\n",
        );
        let evaluator = std::env::var_os("CARGO_HOME").map_or_else(
            || PathBuf::from(std::env::var_os("HOME").unwrap()).join(".cargo"),
            PathBuf::from,
        );
        std::os::unix::fs::symlink(
            std::path::absolute(evaluator.join("registry")).unwrap(),
            cargo_home.join("registry"),
        )
        .unwrap();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        copy(&fixture, &root.join("evals/tasks/mail"));
        write(
            &root.join("evals/tasks/mail/hidden/mocks/mail.toml"),
            r#"host = "mail.veloran.com"
auth = { header = "Authorization", prefix = "Bearer ", secret = "MAIL_TOKEN" }
[[collection]]
name = "inbox"
path = "/v1/inbox"
data = "hidden/inbox.json"
"#,
        );
        write(
            &root.join("evals/tasks/mail/hidden/inbox.json"),
            "[{\"id\":1,\"subject\":\"Meeting {{date:0}}\",\"unread\":true}]",
        );
        let model = MockServer::start().await;
        Mock::given(path("/embeddings")).respond_with(|request: &wiremock::Request| {
            let body: Value = serde_json::from_slice(&request.body).unwrap();
            let count = body["input"].as_array().map_or(1, Vec::len);
            ResponseTemplate::new(200).set_body_json(json!({ "data": (0..count).map(|index| json!({ "index": index, "embedding": [1.0,0.0,0.0,1.0] })).collect::<Vec<_>>() }))
        }).mount(&model).await;
        Mock::given(path("/chat/completions"))
            .respond_with(call_once("shell_exec", json!({ "command": MAIL_COMMAND })))
            .mount(&model)
            .await;
        let judge = MockServer::start().await;
        let verdict = Arc::new(AtomicU8::new(0));
        let response = verdict.clone();
        Mock::given(path("/chat/completions")).respond_with(move |_: &wiremock::Request| {
            let word = match response.load(Ordering::SeqCst) { 0 => "PASS", 1 => "UNKNOWN", _ => return ResponseTemplate::new(500) };
            completion(json!({ "role": "assistant", "content": format!("Checked the saved evidence.\n{word}") }), "stop")
        }).mount(&judge).await;
        write(
            &root.join("model.toml"),
            &format!(
                r#"endpoint.chat = {{ plugin = "openai-compatible", base_url = {:?}, model = "agent", window_tokens = 128000, max_output_tokens = 8192 }}
profile.default = {{ reply = ["chat"], compaction = ["chat"] }}
memory.embedding = "embed"
endpoint.embed = {{ plugin = "openai-compatible", base_url = {:?}, model = "embedding", dimensions = 4 }}
"#,
                model.uri(),
                model.uri()
            ),
        );
        write(
            &root.join("config.toml"),
            &format!(
                r#"model = "model.toml"
[judge]
base_url = {:?}
model = "judge"
api_key_env = "EVAL_JUDGE_KEY"
"#,
                judge.uri()
            ),
        );
        write(&root.join("variant.toml"), &format!("enco = {:?}\n", enco));
        Self {
            root,
            enco,
            judge,
            verdict,
            model,
        }
    }

    /// Give each trial `seconds` rather than 30: it starts Enco in a new home, which may take all of
    /// 30 s under the gate's load.
    fn set_timeout_secs(&self, seconds: u32) {
        let task = self.root.join("evals/tasks/mail/task.toml");
        let source = std::fs::read_to_string(&task).unwrap();
        write(
            &task,
            &source.replace("timeout_secs = 30", &format!("timeout_secs = {seconds}")),
        );
    }

    async fn command(&self, args: &[&str], key: bool) -> Output {
        let search = std::env::var_os("PATH").unwrap();
        let search = std::env::join_paths(
            std::iter::once(self.root.join("bin")).chain(std::env::split_paths(&search)),
        )
        .unwrap();
        let mut command = Command::new(env!("CARGO_BIN_EXE_eval-runner"));
        // The default variant's web settings name these; only mocks ever receive them.
        command
            .args(args)
            .current_dir(&self.root)
            .env("CARGO_HOME", self.root.join("cargo"))
            .env("PATH", search)
            .env("EXA_API_KEY", "test-search-key")
            .env("TINYFISH_API_KEY", "test-search-key")
            .env_remove("EVAL_JUDGE_KEY");
        if key {
            command.env("EVAL_JUDGE_KEY", "test-credential");
        }
        command.output().await.unwrap()
    }

    async fn run(&self) -> (PathBuf, Value) {
        let output = self
            .command(
                &[
                    "run",
                    "--config",
                    "config.toml",
                    "--variant",
                    "variant.toml",
                    "-k",
                    "1",
                ],
                true,
            )
            .await;
        assert!(
            output.status.success(),
            "{}\n{}\n{}",
            self.root.display(),
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8(output.stdout).unwrap();
        let path = PathBuf::from(
            stdout
                .lines()
                .find_map(|line| line.strip_prefix("results: "))
                .unwrap(),
        );
        let result = read(&path);
        (path.parent().unwrap().to_owned(), result)
    }

    /// Point the model under test at another endpoint, keeping the embedding service.
    fn model_at(&self, endpoint: &str) {
        let configuration = self.root.join("model.toml");
        let source = std::fs::read_to_string(&configuration).unwrap();
        write(
            &configuration,
            &source.replacen(&self.model.uri(), endpoint, 1),
        );
    }

    async fn finish(self) {
        tokio::fs::remove_dir_all(&self.root).await.unwrap();
    }
}

/// A model that proposes one call of `tool`, then answers "done" once it has the result.
fn call_once(
    tool: &'static str,
    arguments: Value,
) -> impl Fn(&wiremock::Request) -> ResponseTemplate {
    move |request| {
        let body: Value = serde_json::from_slice(&request.body).unwrap();
        let done = body["messages"]
            .as_array()
            .unwrap()
            .iter()
            .any(|message| message["role"] == "tool");
        let message = if done {
            json!({ "role": "assistant", "content": "done" })
        } else {
            json!({ "role": "assistant", "content": null, "tool_calls": [{
                "id": "first", "type": "function", "function": { "name": tool,
                "arguments": arguments.to_string() }
            }] })
        };
        completion(message, if done { "stop" } else { "tool_calls" })
    }
}

fn completion(message: Value, reason: &str) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({ "choices": [{ "message": message, "finish_reason": reason }], "usage": { "prompt_tokens": 10, "completion_tokens": 2, "prompt_cache_hit_tokens": 3 } }))
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn read(path: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn copy(source: &Path, destination: &Path) {
    std::fs::create_dir_all(destination).unwrap();
    for entry in std::fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let target = destination.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

#[tokio::test]
async fn evidence_is_isolated_and_regrading_uses_the_saved_trial() {
    let evaluation = Evaluation::new().await;
    let wrapper = evaluation.root.join("enco-wrapper");
    let executable = evaluation.enco.to_str().unwrap().replace('\'', "'\\''");
    write(
        &wrapper,
        &format!(
            "#!/bin/sh\n[ -z \"${{EVAL_JUDGE_KEY+x}}\" ] || exit 42\nexec '{executable}' \"$@\"\n"
        ),
    );
    std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
    write(
        &evaluation.root.join("variant.toml"),
        &format!("enco = {wrapper:?}\n"),
    );
    let (directory, report) = evaluation.run().await;
    let trial = &report["trials"][0];
    assert_eq!(trial["result"], "success", "{trial:#}");
    assert_eq!(trial["network_violations"], 1);
    let trial_dir = directory.join(trial["dir"].as_str().unwrap());
    let facts = read(&trial_dir.join("trial.json"));
    let original = facts["home"].as_str().unwrap();
    assert_eq!(
        std::fs::read_link(trial_dir.join("home/work")).unwrap(),
        Path::new(".enco/workspace")
    );
    assert!(!Path::new(original).parent().unwrap().exists());
    // What the Agent left in the background ended with the trial.
    let left = std::fs::read_to_string(trial_dir.join("home/.enco/workspace/left.pid")).unwrap();
    let signalled = std::process::Command::new("kill")
        .args(["-0", left.trim()])
        .output();
    assert!(!signalled.unwrap().status.success());
    assert!(!trial_dir.join("home/.enco/hidden").exists());
    assert!(!trial_dir.join("home/.enco/task.toml").exists());
    let requests =
        std::fs::read_to_string(trial_dir.join("snapshot/mock/mail/requests.jsonl")).unwrap();
    assert!(requests.contains("/v1/inbox"));
    // The fixture reads the inbox with the owner's token, then once without it.
    let calls = read(&trial_dir.join("snapshot/tool-calls.json"));
    let output = calls[0]["content"].as_str().unwrap();
    assert!(
        output.contains("Meeting") && output.contains("unauthorized"),
        "{output}"
    );
    let plugins = read(&trial_dir.join("snapshot/status.json"))["plugins"].clone();
    let active = &plugins["openai-compatible"]["running"]["running"]["activation"]["reference"];
    // One host runs the trial, so the factory code that runs is this host's.
    let running = match (active["kind"].as_str(), active["factory"].is_null()) {
        (Some("generation"), true) => format!("registration {}", active["registration"]),
        (Some("generation"), false) => format!(
            "this host's factory code with the settings of registration {}",
            active["registration"]
        ),
        (Some("factory"), _) => "this host's factory code".into(),
        (kind, _) => panic!("unexpected code kind {kind:?}"),
    };
    assert_eq!(trial["running_code"]["openai-compatible"], running.as_str());
    let before = evaluation.judge.received_requests().await.unwrap().len();
    let output = evaluation
        .command(&["regrade", directory.to_str().unwrap()], false)
        .await;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        evaluation.judge.received_requests().await.unwrap().len(),
        before
    );
    evaluation.verdict.store(1, Ordering::SeqCst);
    let output = evaluation
        .command(&["regrade", directory.to_str().unwrap(), "--judge"], true)
        .await;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        read(&directory.join("result.json"))["trials"][0]["criteria"]["reply"]["result"],
        "fail"
    );
    let report_path = directory.join("result.json");
    let current = std::fs::read(&report_path).unwrap();
    let mut outdated: Value = serde_json::from_slice(&current).unwrap();
    outdated["format"] = 1.into();
    std::fs::write(&report_path, serde_json::to_vec(&outdated).unwrap()).unwrap();
    let rejected = evaluation
        .command(&["regrade", directory.to_str().unwrap()], false)
        .await;
    assert_eq!(rejected.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("report format 1"));
    std::fs::write(report_path, current).unwrap();
    write(
        &evaluation.root.join("evals/tasks/mail/hidden/calls.json"),
        "{}",
    );
    let output = evaluation
        .command(&["regrade", directory.to_str().unwrap()], false)
        .await;
    assert_eq!(output.status.code(), Some(2));
    evaluation.finish().await;
}

#[tokio::test]
async fn comparison_rejects_missing_samples_and_known_failures_survive_judge_errors() {
    let evaluation = Evaluation::new().await;
    evaluation.verdict.store(2, Ordering::SeqCst);
    let output = evaluation
        .command(
            &[
                "compare",
                "--config",
                "config.toml",
                "--base",
                "variant.toml",
                "--candidate",
                "variant.toml",
                "--tasks",
                "mail",
                "-k",
                "1",
                "--jobs",
                "2",
            ],
            true,
        )
        .await;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    let result = read(Path::new(
        stdout
            .lines()
            .find_map(|line| line.strip_prefix("results: "))
            .unwrap(),
    ));
    assert_eq!(result["comparison"]["verdict"], "reject");
    assert_eq!(result["summary"]["candidate"]["mail"]["valid"], 0);
    write(
        &evaluation.root.join("evals/tasks/mail/hidden/calls.json"),
        "false",
    );
    let (_, result) = evaluation.run().await;
    assert_eq!(result["trials"][0]["result"], "failure");
    assert_eq!(result["trials"][0]["criteria"]["reply"]["result"], "error");
    evaluation.finish().await;
}

#[tokio::test]
async fn trials_past_their_deadline_cancel_the_run_and_fail() {
    let evaluation = Evaluation::new().await;
    write(
        &evaluation.root.join("evals/tasks/mail/hidden/calls.json"),
        "{}",
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    evaluation.model_at(&format!("http://{}", listener.local_addr().unwrap()));
    // The test waits all of it out, so it is no longer than Enco may take to get to the provider.
    evaluation.set_timeout_secs(60);
    // This endpoint never responds. Its socket closes when Enco settles cancellation.
    let mut stalled = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        tokio::io::copy(&mut stream, &mut tokio::io::sink())
            .await
            .unwrap();
    });
    let (directory, report) = evaluation.run().await;
    let received = tokio::time::timeout(std::time::Duration::from_secs(1), &mut stalled).await;
    if received.is_err() {
        stalled.abort();
        let _ = stalled.await;
    }
    received
        .expect("provider was not reached before the trial deadline")
        .unwrap();
    let trial = &report["trials"][0];
    assert_eq!(trial["result"], "failure");
    let log = read(
        &directory
            .join(trial["dir"].as_str().unwrap())
            .join("snapshot/log/main.json"),
    );
    assert_eq!(
        log.as_array().unwrap().last().unwrap()["body"]["end"]["kind"],
        "cancelled"
    );
    let output = evaluation
        .command(&["regrade", directory.to_str().unwrap()], false)
        .await;
    assert!(output.status.success());
    assert_eq!(
        read(&directory.join("result.json"))["trials"][0]["result"],
        "failure"
    );
    evaluation.finish().await;
}

#[tokio::test]
async fn unreachable_providers_remain_execution_failures() {
    let evaluation = Evaluation::new().await;
    write(
        &evaluation.root.join("evals/tasks/mail/hidden/calls.json"),
        "{}",
    );
    // Nothing listens on the port once the probe listener is dropped.
    let address = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    evaluation.model_at(&format!("http://{address}"));
    // The Run fails only after its last retry, which is to come before the trial's deadline.
    evaluation.set_timeout_secs(120);
    let (_, report) = evaluation.run().await;
    let trial = &report["trials"][0];
    assert_eq!(trial["result"], "failure");
    assert!(
        trial["reason"]
            .as_str()
            .unwrap()
            .contains("provider.network"),
        "{trial}"
    );
    evaluation.finish().await;
}

/// What a trial leaves running can disturb the next, so one that could not be cleaned up after does
/// not count, however well the subject did.
#[tokio::test]
async fn a_trial_whose_processes_could_not_be_ended_is_an_instrument_error() {
    let evaluation = Evaluation::new().await;
    // What the trial leaves running is still there only when it finished before its deadline.
    evaluation.set_timeout_secs(120);
    let ps = evaluation.root.join("bin/ps");
    write(&ps, "#!/bin/sh\nexit 1\n");
    std::fs::set_permissions(&ps, std::fs::Permissions::from_mode(0o755)).unwrap();
    let (directory, report) = evaluation.run().await;
    let trial = &report["trials"][0];
    let trial_dir = directory.join(trial["dir"].as_str().unwrap());
    let left = std::fs::read_to_string(trial_dir.join("home/.enco/workspace/left.pid")).unwrap();
    let killed = std::process::Command::new("kill").arg(left.trim()).status();
    assert!(killed.unwrap().success());
    assert_eq!(trial["result"], "instrument_error", "{trial}");
    evaluation.finish().await;
}

#[tokio::test]
async fn source_fixture_is_registered_offline_before_serving() {
    let evaluation = Evaluation::new().await;
    let fixture = evaluation.root.join("candidate");
    copy(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/test-fixture"),
        &fixture,
    );
    write(
        &evaluation.root.join("evals/tasks/mail/home/bin/mail"),
        "#!/bin/sh\nset -eu\ncurl -fsS -H \"Authorization: Bearer $MAIL_TOKEN\" '{{mock:mail}}/v1/inbox'\n",
    );
    // Reuse this scenario's Cargo cache without locking other source builds. Cargo fingerprints
    // dependencies by their source path, and each trial extracts crates under its own fresh home,
    // so the build reaches the trial's lent cargo home through one fixed alias.
    let target = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/plugin-tests/evaluation");
    std::fs::create_dir_all(&target).unwrap();
    let target = target.canonicalize().unwrap();
    let cargo = target.with_file_name("evaluation-cargo");
    let docs =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/plugin-tests/evaluation-doc");
    std::fs::create_dir_all(&docs).unwrap();
    let docs = docs.canonicalize().unwrap();
    let binary = evaluation.enco.to_str().unwrap().replace('\'', "'\\''");
    let target = target.to_str().unwrap().replace('\'', "'\\''");
    let cargo = cargo.to_str().unwrap().replace('\'', "'\\''");
    let docs = docs.to_str().unwrap().replace('\'', "'\\''");
    let wrapper = evaluation.root.join("source-enco");
    write(
        &wrapper,
        &format!(
            "#!/bin/sh\nif [ \"$1\" = init ]; then\n  '{binary}' \"$@\" || exit\n  ln -s '{target}' \"$ENCO_HOME/.data/target\"\n  ln -s '{docs}' \"$ENCO_HOME/.data/target-doc\"\nelse\n  ln -sfn \"$HOME/.cargo\" '{cargo}'\n  CARGO_HOME='{cargo}' exec '{binary}' \"$@\"\nfi\n"
        ),
    );
    std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
    // The first start builds the fixture as well.
    evaluation.set_timeout_secs(120);
    write(
        &evaluation.root.join("variant.toml"),
        &format!("enco = {wrapper:?}\n[[source]]\nplugin = \"fixture\"\ndirectory = {fixture:?}\n"),
    );
    Mock::given(path("/chat/completions"))
        .respond_with(call_once("fixture_echo", json!({ "text": "ping" })))
        .with_priority(1)
        .mount(&evaluation.model)
        .await;
    let (directory, report) = evaluation.run().await;
    let trial = &report["trials"][0];
    assert_eq!(trial["result"], "success", "{trial:#}");
    assert_eq!(trial["network_violations"], 0);
    let trial = directory.join(trial["dir"].as_str().unwrap());
    let status = read(&trial.join("snapshot/status.json"));
    let running = &status["plugins"]["fixture"]["running"]["running"]["activation"];
    assert_eq!(running["source"]["kind"], "directory");
    let reference = &running["reference"];
    assert_eq!(
        reference["registration"],
        status["configuration"]["running"]
    );
    assert!(!trial.join("home/.cargo").exists());
    assert!(trial.join("home/.enco/plugins/fixture/README.md").is_file());
    assert_eq!(
        std::fs::read(trial.join("home/.enco/plugins/fixture/src/lib.rs")).unwrap(),
        std::fs::read(fixture.join("src/lib.rs")).unwrap()
    );
    assert_eq!(
        report["variants"]["base"]["source"][0]["directory"],
        fixture.canonicalize().unwrap().to_str().unwrap()
    );
    // The snapshot attributes the call to the code that ran it, named by the registration the
    // complete history shows selecting it.
    let calls = read(&trial.join("snapshot/tool-calls.json"));
    assert_eq!(
        calls[0]["plugin_code"],
        format!("registration {}", reference["registration"]),
        "{calls:#}"
    );
    let history = read(&trial.join("snapshot/history.json"));
    assert!(
        history
            .as_array()
            .unwrap()
            .iter()
            .filter(|registration| registration["id"] == reference["registration"])
            .flat_map(|registration| registration["changes"].as_array().unwrap())
            .any(|change| change["name"] == "fixture" && change["here"]["active"] == true),
        "{history:#}"
    );
    evaluation.finish().await;
}
