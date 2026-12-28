#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stderr,
    reason = "shared test support fails the test by panicking"
)]
pub mod bot;
pub mod channel;

use crate::{client, protocol::ServerMessage};
use enco_core::*;
use enco_host::{FullNodeStore, MachineClock, SpaceStore, StorePaths};
use serde_json::json;
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::{Child, ChildStderr},
};
use wiremock::{Mock, MockServer, ResponseTemplate, matchers::path};
/// The secrets every test daemon is given once it runs, as the owner gives them.
pub const SECRETS: [(&str, &str); 3] = [
    ("ENCO_TEST_API_KEY", "enco-test-secret"),
    ("ENCO_TEST_SECOND_API_KEY", "enco-second-test-secret"),
    ("ENCO_TEST_TELEGRAM_TOKEN", "42:test-secret"),
];

/// The name of every test home's node, which `enco init` gives it.
pub const NODE: &str = "test-node";

/// The store kept in `directory`, laid out as `enco init` lays out `.data`, with its Space
/// founded first; a founded Space is left as it is.
///
/// The founder declares no address, and its keys for the link are text no store reads: such a
/// home is opened by tests alone, never served.
pub async fn open_store(directory: &Path, workspace: PathBuf) -> FullNodeStore {
    let paths = || StorePaths {
        home: Home::new(directory.parent().unwrap().into()).unwrap(),
        db: directory.join("enco.db"),
        blobs: directory.join("blobs"),
        artifacts: directory.join("artifacts"),
    };
    SpaceStore::found(&paths(), || {
        let key_file = directory.join("keys/secrets.key");
        Ok::<_, enco_host::OpenStoreError>(enco_host::Entrant {
            name: NODE.parse().unwrap(),
            kind: MemberKind::full(enco_host::secrets::ensure_key_pair(&key_file).unwrap()),
            identity_key: IdentityKey::new(format!("identity key of {NODE}")),
            endpoint: EndpointId::new(format!("endpoint of {NODE}")),
            addresses: Default::default(),
        })
    })
    .await
    .unwrap();
    let opened = SpaceStore::open(paths()).await.unwrap();
    let unlinked = std::sync::Arc::new(enco_host::link::Unlinked);
    let space = opened
        .serve(unlinked, Arc::new(MachineClock))
        .await
        .unwrap();
    FullNodeStore::over(space, workspace).await.unwrap()
}

/// The plugin runtime of a node whose open secrets are `values`, each a Space secret at version 1.
pub fn runtime(values: &[(&str, &str)]) -> enco_wasm::WasmRuntime {
    let open = enco_kernel::OpenSecrets::from_iter(values.iter().map(|&(name, value)| {
        let secret = enco_kernel::OpenSecret {
            value: enco_kernel::SecretValue::new(value.into()).unwrap(),
            version: enco_kernel::SecretVersion {
                scope: Scope::Space,
                number: 1,
            },
        };
        (name.parse().unwrap(), secret)
    }));
    let secrets = tokio::sync::watch::Sender::new(std::sync::Arc::new(open));
    enco_wasm::WasmRuntime::new(std::sync::Arc::new(secrets)).unwrap()
}

/// Every piece of evidence the store at `root` holds: each mapping record and each response.
pub async fn evidence(root: &Path, store: &dyn enco_kernel::Store) -> Vec<Vec<u8>> {
    let db = rusqlite::Connection::open(root.join("enco.db")).unwrap();
    let hashes: Vec<ContentHash> = db
        .prepare("SELECT hash FROM evidence")
        .unwrap()
        .query_map([], |row| row.get::<_, String>(0))
        .unwrap()
        .map(|hash| hash.unwrap().parse().unwrap())
        .collect();
    let mut all = Vec::new();
    for hash in hashes {
        all.push(store.evidence(&hash).await.unwrap());
    }
    all
}

pub struct Daemon {
    pub child: Child,
    pub root: tempfile::TempDir,
    pub startup_log: String,
    // Keep the pipe open so the daemon can continue writing diagnostics.
    _stderr: tokio::io::Lines<BufReader<ChildStderr>>,
}

impl Daemon {
    pub async fn start(server: &MockServer, plugin: &str) -> Self {
        Self::start_config(&Self::config(server, plugin)).await
    }

    pub fn config(server: &MockServer, plugin: &str) -> String {
        let base_url = server.uri();
        format!(
            r#"[owner]
timezone = "UTC"

[endpoint.chat]
plugin = {plugin:?}
base_url = {base_url:?}
model = 'mock'
secret = 'ENCO_TEST_API_KEY'
window_tokens = 128000
max_output_tokens = 8192

[profile.default]
reply = ['chat']
compaction = ['chat']

[memory]
embedding = "embed"

[endpoint.embed]
plugin = "openai-compatible"
base_url = {base_url:?}
model = 'embed'
dimensions = 4
"#
        )
    }

    pub async fn start_config(config: &str) -> Self {
        Self::start_config_with(config, &[]).await
    }

    /// Start the daemon of a new home holding `config` and `files`, each a path relative to the
    /// home with its text; the first start registers them all.
    pub async fn start_config_with(config: &str, files: &[(&str, &str)]) -> Self {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir(root.path().join(".data")).unwrap();
        std::fs::write(root.path().join("config.toml"), config).unwrap();
        initialize(root.path()).await;
        for (relative, text) in files {
            let file = root.path().join(relative);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        }
        Self::start_home(root).await
    }

    /// Start the daemon of the initialized home `root`, and set [`SECRETS`] through it.
    pub async fn start_home(root: tempfile::TempDir) -> Self {
        let daemon = Self::serve_home(root).await;
        for (name, value) in SECRETS {
            daemon.set_secret(name, value).await;
        }
        daemon
    }

    /// Start the daemon of the home `root`, setting no secrets: a node that cannot yet open
    /// them, or whose secrets are another test's subject.
    pub async fn serve_home(root: tempfile::TempDir) -> Self {
        let (child, stderr, startup_log) = spawn(root.path(), &[]).await;
        Self {
            child,
            root,
            startup_log,
            _stderr: stderr,
        }
    }

    /// Set the Space secret `name` to `value` through the daemon, as `enco secret set` does; it
    /// is in effect when this returns.
    pub async fn set_secret(&self, name: &str, value: &str) {
        let set = crate::protocol::FullNodeCommand::SetSecret {
            name: name.parse().unwrap(),
            value: value.into(),
            scope: Scope::Space,
        };
        self.connect().await.request(set).await.unwrap();
    }

    /// Remove the Space secret `name` through the daemon; it is out of effect when this returns.
    pub async fn remove_secret(&self, name: &str) {
        let remove = crate::protocol::FullNodeCommand::RemoveSecret {
            name: name.parse().unwrap(),
            scope: Scope::Space,
        };
        self.connect().await.request(remove).await.unwrap();
    }

    /// Status as JSON once the channel account `account` is in a state of `kind`.
    ///
    /// An account's connection opens and stops on its own after the secrets it reads change,
    /// and status is the only place the daemon shows its state, so this polls status.
    pub async fn until_channel(&self, account: &str, kind: &str) -> serde_json::Value {
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                let status = self.status().await;
                let state = status["node"]["channels"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|channel| channel["name"] == account)
                    .map(|channel| channel["state"]["kind"].clone());
                if state.is_some_and(|state| state == kind) {
                    return status;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("the channel account did not reach the state")
    }

    /// Status as JSON.
    pub async fn status(&self) -> serde_json::Value {
        let status = crate::protocol::Command::Status {
            output: crate::protocol::Output::Json,
        };
        self.connect().await.request(status).await.unwrap()
    }

    pub async fn restart(&mut self) {
        self.restart_without(&[]).await;
    }

    pub async fn restart_without(&mut self, variables: &[&str]) {
        let (child, stderr, startup_log) = spawn(self.root.path(), variables).await;
        self.child = child;
        self._stderr = stderr;
        self.startup_log = startup_log;
    }

    pub async fn connect(&self) -> client::Client {
        client::Client::connect(&self.root.path().join(".data/enco.sock"))
            .await
            .unwrap()
    }

    pub async fn stop(&mut self) {
        self.child.kill().await.unwrap();
        self.child.wait().await.unwrap();
    }

    /// Wait until the daemon has stopped by itself; how it exited, and everything it wrote to
    /// standard error, startup included.
    pub async fn exit_with_log(&mut self) -> (std::process::ExitStatus, String) {
        let exited = tokio::time::timeout(Duration::from_secs(60), self.child.wait());
        let status = exited.await.expect("the daemon went on running").unwrap();
        (status, self.log().await)
    }

    /// Stop the daemon, and return everything it wrote to standard error, startup included.
    pub async fn stop_with_log(&mut self) -> String {
        self.stop().await;
        self.log().await
    }

    /// Everything the daemon, which has exited, wrote to standard error.
    async fn log(&mut self) -> String {
        let mut log = self.startup_log.clone();
        while let Some(line) = self._stderr.next_line().await.unwrap() {
            log.push_str(&line);
            log.push('\n');
        }
        log
    }
}

pub fn running_activation(plugin: &serde_json::Value) -> &serde_json::Value {
    &plugin["running"]["running"]["activation"]
}

/// The plugin's code an activation in a status selects.
pub fn activation_code(activation: &serde_json::Value) -> PluginCode {
    serde_json::from_value::<PluginActivation>(activation["reference"].clone())
        .unwrap()
        .code()
}

/// The code a plugin runs, named with its plugin, from its status.
pub fn running_code(plugin: &serde_json::Value) -> CodeRef {
    CodeRef {
        plugin: serde_json::from_value(plugin["running"]["id"].clone()).unwrap(),
        code: activation_code(running_activation(plugin)),
    }
}

pub async fn finish(client: &mut client::Client) -> Vec<Entry> {
    finish_with_timeout(client, Duration::from_secs(30)).await
}

pub async fn finish_with_timeout(client: &mut client::Client, timeout: Duration) -> Vec<Entry> {
    tokio::time::timeout(timeout, async {
        let mut entries = vec![];
        while let Some(line) = client.reader.next_line().await.unwrap() {
            match serde_json::from_str::<ServerMessage>(&line).unwrap() {
                ServerMessage::Entry { entry } => {
                    let done = matches!(entry.body, EntryBody::RunEnded { .. });
                    entries.push(*entry);
                    if done {
                        return entries;
                    }
                }
                ServerMessage::Error { code, message, .. } => panic!("{code}: {message}"),
                _ => {}
            }
        }
        panic!("connection closed before Run ended");
    })
    .await
    .expect("Run did not finish")
}

pub fn response(message: serde_json::Value, reason: &str) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({
        "choices": [{ "message": message, "finish_reason": reason }],
        "usage": {
            "prompt_tokens": 10,
            "completion_tokens": 2,
            "prompt_cache_hit_tokens": 3,
        },
    }))
}

/// A service-side tool proposal; the host assigns its own CallId when accepting it.
pub fn tool_message(id: &str, name: &str, arguments: serde_json::Value) -> serde_json::Value {
    json!({
        "role": "assistant",
        "content": null,
        "tool_calls": [{
            "id": id,
            "type": "function",
            "function": { "name": name, "arguments": arguments.to_string() },
        }],
    })
}

/// A service that embeds and answers every chat request with "hello".
pub async fn hello_service() -> MockServer {
    let server = MockServer::start().await;
    embeddings(&server).await;
    Mock::given(path("/chat/completions"))
        .respond_with(response(
            json!({ "role": "assistant", "content": "hello" }),
            "stop",
        ))
        .mount(&server)
        .await;
    server
}

pub async fn embeddings(server: &MockServer) {
    Mock::given(path("/embeddings"))
        .respond_with(|request: &wiremock::Request| {
            let body: serde_json::Value = serde_json::from_slice(&request.body).unwrap();
            let inputs = body["input"].as_array().unwrap();
            let embeddings: Vec<_> = inputs
                .iter()
                .enumerate()
                .map(|(index, _)| {
                    let mut embedding = json!({ "embedding": [1., 0., 0., 1.] });
                    // Gemini omits the zero index. Exercise that wire shape in every memory test.
                    if index != 0 {
                        embedding["index"] = json!(index);
                    }
                    embedding
                })
                .collect();
            ResponseTemplate::new(200).set_body_json(json!({ "data": embeddings }))
        })
        .mount(server)
        .await;
}

async fn spawn(
    root: &Path,
    absent: &[&str],
) -> (Child, tokio::io::Lines<BufReader<ChildStderr>>, String) {
    let mut command = tokio::process::Command::new(env!("CARGO_BIN_EXE_enco"));
    command
        .arg("serve")
        .env("PATH", without_git(root))
        .env("ENCO_HOME", root)
        .env("CARGO_NET_OFFLINE", "true")
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    for variable in absent {
        command.env_remove(variable);
    }
    let mut child = command.spawn().unwrap();
    let mut startup_log = String::new();
    let mut stderr = BufReader::new(child.stderr.take().unwrap()).lines();
    tokio::time::timeout(Duration::from_secs(60), async {
        while let Some(line) = stderr.next_line().await.unwrap() {
            startup_log.push_str(&line);
            startup_log.push('\n');
            if line.contains("Enco ready") {
                return;
            }
            eprintln!("daemon startup: {line}");
        }
        panic!("daemon ended before accepting connections");
    })
    .await
    .expect("daemon startup timed out");
    (child, stderr, startup_log)
}

pub fn is_reminder(entry: &Entry, id: ScheduleId) -> bool {
    let EntryBody::EventConsumed { event } = &entry.body else {
        return false;
    };
    matches!(event.body, EventBody::Reminder { schedule, .. } if schedule == id)
}

/// Run `enco` with `arguments` in the home at `root` until it ends; what it answered.
pub async fn enco(root: &Path, arguments: &[&str]) -> std::process::Output {
    let output = tokio::process::Command::new(env!("CARGO_BIN_EXE_enco"))
        .args(arguments)
        .env("PATH", without_git(root))
        .env("ENCO_HOME", root)
        .kill_on_drop(true)
        .output();
    tokio::time::timeout(Duration::from_secs(120), output)
        .await
        .unwrap()
        .unwrap()
}

pub async fn initialize(root: &Path) {
    let output = tokio::process::Command::new(env!("CARGO_BIN_EXE_enco"))
        .args(["init", "--name", NODE])
        .env("PATH", without_git(root))
        .env("ENCO_HOME", root)
        .output()
        .await
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// All daemon scenarios exercise a home without a repository or a usable Git executable.
pub fn without_git(root: &Path) -> std::ffi::OsString {
    use std::os::unix::fs::PermissionsExt;
    let bin = root.join("test-bin");
    std::fs::create_dir_all(&bin).unwrap();
    let git = bin.join("git");
    std::fs::write(&git, "#!/bin/sh\nexit 99\n").unwrap();
    std::fs::set_permissions(&git, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::env::join_paths(
        std::iter::once(bin).chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
    )
    .unwrap()
}

/// Each source scenario keeps a warm Cargo cache without locking other builds.
pub fn build_target(root: &Path, scenario: &str) {
    let targets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/plugin-tests");
    for (shared, link) in [
        (scenario.to_owned(), ".data/target"),
        (format!("{scenario}-doc"), ".data/target-doc"),
    ] {
        let target = targets.join(shared);
        std::fs::create_dir_all(&target).unwrap();
        std::os::unix::fs::symlink(target.canonicalize().unwrap(), root.join(link)).unwrap();
    }
}

pub fn copy_plugin(name: &str, root: &Path) {
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../plugins")
        .join(name);
    copy_directory(&source, &root.join("plugins").join(name));
}

pub fn copy_directory(source: &Path, destination: &Path) {
    std::fs::create_dir_all(destination).unwrap();
    for entry in std::fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        if entry.file_name() == "target" {
            continue;
        }
        let destination = destination.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_directory(&entry.path(), &destination);
        } else {
            std::fs::copy(entry.path(), destination).unwrap();
        }
    }
}

/// Mapper or Provider code that a registration brought, for the one plugin a test opens.
pub fn registered_code(registration: u64) -> enco_core::CodeRef {
    enco_core::CodeRef::from(enco_core::GenerationCode {
        id: enco_core::GenerationId {
            registration: enco_core::RegistrationId(registration),
            plugin: "01J0000000000000000000TEST".parse().unwrap(),
        },
        factory: None,
    })
}
