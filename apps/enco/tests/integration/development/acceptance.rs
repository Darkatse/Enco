use super::*;
use enco_core::StoredOutcome;

#[tokio::test]
async fn first_start_rejects_a_failed_source_build() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let server = MockServer::start().await;
    std::fs::write(
        home.join("config.toml"),
        Daemon::config(&server, "openai-compatible"),
    )
    .unwrap();
    support::initialize(home).await;
    support::link_cargo_caches(home, "bootstrap-failure");
    support::copy_directory(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/test-fixture"),
        &home.join("plugins/fixture"),
    );
    std::fs::write(
        home.join("plugins/fixture/src/lib.rs"),
        "fn invalid() { ??? }",
    )
    .unwrap();
    let mut command = tokio::process::Command::new(env!("CARGO_BIN_EXE_enco"));
    command
        .arg("serve")
        .env("ENCO_HOME", home)
        .env("CARGO_NET_OFFLINE", "true")
        .kill_on_drop(true);
    let output = tokio::time::timeout(Duration::from_secs(60), command.output())
        .await
        .unwrap()
        .unwrap();
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("cargo clippy"), "{error}");
    let store = support::open_store(&home.join(".data"), home.join("workspace")).await;
    let state = store.registry().await.unwrap();
    assert!(state.registrations.is_empty() && state.node.configuration.is_none());
}

#[tokio::test]
async fn first_start_checks_the_pinned_toolchain_before_cargo() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let server = MockServer::start().await;
    std::fs::write(
        home.join("config.toml"),
        Daemon::config(&server, "openai-compatible"),
    )
    .unwrap();
    support::initialize(home).await;
    support::copy_directory(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/test-fixture"),
        &home.join("plugins/fixture"),
    );
    let toolchain: toml::Table = toml::from_str(
        &std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../rust-toolchain.toml"),
        )
        .unwrap(),
    )
    .unwrap();
    let channel = toolchain["toolchain"]["channel"].as_str().unwrap();
    let tools = tempfile::tempdir().unwrap();
    let cargo_ran = tools.path().join("cargo-ran");
    script(
        &tools.path().join("cargo"),
        &format!("touch '{}'\nexit 1", cargo_ran.display()),
    );
    // A compiler that fails is reported in its own words, whatever they are.
    script(
        &tools.path().join("rustc"),
        "echo 'no such toolchain' >&2\nexit 1",
    );
    let error = serve_with_tools(home, tools.path()).await;
    assert!(
        error.contains("`rustc` fails under it:\nno such toolchain\n"),
        "{error}"
    );
    // A sysroot without the plugin target.
    let sysroot = tempfile::tempdir().unwrap();
    fake_rustc(tools.path(), "1.0.0", sysroot.path());
    let error = serve_with_tools(home, tools.path()).await;
    assert!(
        error.contains(&format!(
            "builds with Rust {channel}, but the environment its build gets leads to a `rustc` of release 1.0.0"
        )),
        "{error}"
    );
    fake_rustc(tools.path(), channel, sysroot.path());
    let error = serve_with_tools(home, tools.path()).await;
    assert!(
        error.contains("lacks the `wasm32-wasip2` target")
            && error.contains(&format!(
                "`rustup toolchain install {channel} --profile minimal --component clippy --target wasm32-wasip2`"
            )),
        "{error}"
    );
    assert!(!cargo_ran.exists());
}

/// Start the daemon with `tools` first on `PATH` and its `rustc` as `RUSTC`, expecting it to fail.
async fn serve_with_tools(home: &Path, tools: &Path) -> String {
    let path = std::env::join_paths(
        std::iter::once(tools.to_owned())
            .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
    )
    .unwrap();
    let rustc = tools.join("rustc").into_os_string();
    serve_failing(home, [("PATH", path), ("RUSTC", rustc)]).await
}

/// Start the daemon with `variables` added to its own environment, expecting it to fail; returns
/// what it wrote to standard error.
async fn serve_failing(
    home: &Path,
    variables: impl IntoIterator<Item = (&str, std::ffi::OsString)>,
) -> String {
    let output = tokio::process::Command::new(env!("CARGO_BIN_EXE_enco"))
        .arg("serve")
        .env("ENCO_HOME", home)
        .envs(variables)
        .kill_on_drop(true)
        .output();
    let output = tokio::time::timeout(Duration::from_secs(60), output)
        .await
        .unwrap()
        .unwrap();
    assert!(!output.status.success());
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[tokio::test]
async fn a_first_start_builds_with_the_variables_its_configuration_registers() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let server = MockServer::start().await;
    let configuration = Daemon::config(&server, "openai-compatible");
    let registering = |variables: &[(&str, &Path)]| {
        let variables: toml::Table = variables
            .iter()
            .map(|(name, value)| ((*name).to_owned(), value.to_str().unwrap().into()))
            .collect();
        let table = toml::Table::from_iter([("env".to_owned(), toml::Value::Table(variables))]);
        std::fs::write(
            home.join("config.toml"),
            format!("{configuration}\n{}", toml::to_string(&table).unwrap()),
        )
        .unwrap();
    };
    let tools = tempfile::tempdir().unwrap();
    fake_rustc(tools.path(), "1.0.0", tools.path());
    let rustc = tools.path().join("rustc");
    registering(&[("RUSTC", &rustc)]);
    support::initialize(home).await;
    support::copy_directory(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/test-fixture"),
        &home.join("plugins/fixture"),
    );
    // The daemon's own environment names no compiler: the build asks the registered one, and
    // what repairs it is the table that registered it.
    let error = serve_failing(home, []).await;
    assert!(
        error.contains("leads to a `rustc` of release 1.0.0, which does not go through rustup")
            && error.contains("fix `[env]` in `config.toml`"),
        "{error}"
    );
    // A name that leads to no program is reported as the build looked it up.
    let absent = tools.path().join("absent");
    registering(&[("RUSTC", &absent)]);
    let error = serve_failing(home, []).await;
    assert!(
        error.contains(&format!("leads to no program `{}`", absent.display())),
        "{error}"
    );
    // The host starts `cargo` as well: a compiler alone builds nothing.
    let empty = tempfile::tempdir().unwrap();
    registering(&[("RUSTC", &rustc), ("PATH", empty.path())]);
    let error = serve_failing(home, []).await;
    assert!(error.contains("leads to no program `cargo`"), "{error}");
}

fn fake_rustc(tools: &Path, release: &str, sysroot: &Path) {
    script(
        &tools.join("rustc"),
        &format!(
            "case \"$1\" in\n-vV) printf 'rustc {release}\\nrelease: {release}\\n' ;;\n--print) printf '%s\\n' '{}' ;;\nesac",
            sysroot.display()
        ),
    );
}

fn script(path: &Path, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

pub(super) async fn register_with_agent(daemon: &Daemon) -> Value {
    let entries = tool_results(daemon, REGISTER).await;
    let call = entries
        .iter()
        .find_map(|entry| match &entry.body {
            EntryBody::ToolCallSettled {
                call,
                result:
                    StoredOutcome {
                        outcome: Settlement::Ok,
                        ..
                    },
                ..
            } => Some(*call),
            _ => None,
        })
        .unwrap();
    let status = daemon
        .connect()
        .await
        .request(Command::Status {
            output: protocol::Output::Json,
        })
        .await
        .unwrap();
    let registered = status["recent_registrations"][0].clone();
    assert_eq!(registered["initiator"]["kind"], "agent");
    assert_eq!(registered["initiator"]["call"], json!(call));
    // The Round hands the tool the Session's name, and the registration records it.
    let session = registered["initiator"]["session"]["name"].as_str().unwrap();
    assert!(session.starts_with("tools-"), "{session}");
    let log = daemon
        .connect()
        .await
        .request(FullNodeCommand::Log {
            session: registered["initiator"]["session"]["id"]
                .as_str()
                .unwrap()
                .into(),
            after: None,
        })
        .await
        .unwrap();
    let log: Vec<Entry> = serde_json::from_value(log).unwrap();
    assert!(log.iter().any(
        |entry| matches!(entry.body, EntryBody::ToolCallStarted { call: id, .. } if id == call)
    ));
    assert_eq!(
        registered["initiator"]["reason"],
        "Register source and configuration"
    );
    let home = daemon.root.path();
    let source = enco_host::development::tree::FileTree::read(&home.join("plugins/alpha"))
        .await
        .unwrap()
        .hash();
    let record: (String, String, String) = rusqlite::Connection::open(home.join(".data/enco.db"))
        .unwrap()
        .query_row(
            "SELECT sdk,artifact,toolchain FROM builds WHERE tree=?",
            [source.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_eq!(record.0, super::sdk::sdk().unwrap().hash().to_string());
    // The registration chose alpha's directory, and what runs is that code with the built bytes.
    let alpha = &registered["changes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|change| change["name"] == "alpha")
        .unwrap();
    assert_eq!(alpha["code"]["kind"], "directory");
    assert_eq!(alpha["here"]["active"], true);
    assert_eq!(
        json!(running_code(&status["plugins"]["alpha"]).code),
        json!({"kind": "generation", "registration": registered["id"], "factory": null})
    );
    let running = running_activation(&status["plugins"]["alpha"]);
    assert_eq!(record.1, running["artifact"].as_str().unwrap());
    assert!(record.2.contains("rustc ") && record.2.contains("host:"));
    registered
}

#[tokio::test]
async fn restoring_older_source_rebuilds_pruned_bytes_and_deletion_survives_restart() {
    let service = echo_service().await;
    let mut daemon = Daemon::start(&service, "openai-compatible").await;
    let home = daemon.root.path().to_path_buf();
    support::link_cargo_caches(&home, "old-source");
    daemon
        .connect()
        .await
        .request(FullNodeCommand::PluginScaffold {
            name: "alpha".parse().unwrap(),
        })
        .await
        .unwrap();
    let source = home.join("plugins/alpha/src/lib.rs");
    let template = std::fs::read_to_string(&source).unwrap();
    let mut versions = Vec::new();
    for label in ["one", "two", "three"] {
        std::fs::write(&source, template.replace("Echo the given text", label)).unwrap();
        let applied = apply(&daemon).await;
        use_source(&daemon).await;
        versions.push((
            serde_json::from_value::<enco_core::RegistrationId>(
                applied["registered"]["registration"]["id"].clone(),
            )
            .unwrap(),
            artifact_of(&applied),
            registered_plugin(&applied).0,
        ));
    }
    let (first, hash, original) = versions[0].clone();
    assert!(!home.join(format!(".data/artifacts/{hash}.wasm")).exists());
    daemon
        .connect()
        .await
        .request(FullNodeCommand::Rewind {
            output: protocol::Output::Json,
            arguments: enco_host::development::RewindArguments {
                registration: first.into(),
                paths: None,
                overwrite: false,
            },
        })
        .await
        .unwrap();
    let restored = apply(&daemon).await;
    assert_eq!(restored["builds"][0]["reused"], false);
    assert_eq!(artifact_of(&restored), hash);
    use_source(&daemon).await;
    delete_and_recreate(&mut daemon, &service, original, first).await;
    daemon.stop().await;
}

async fn delete_and_recreate(
    daemon: &mut Daemon,
    service: &MockServer,
    original: PluginId,
    registration: enco_core::RegistrationId,
) {
    let home = daemon.root.path().to_path_buf();
    let requests_before = service.received_requests().await.unwrap().len();
    std::fs::remove_dir_all(home.join("plugins/alpha")).unwrap();
    let deleted = apply(daemon).await;
    assert!(deleted["registered"]["registration"].is_object());
    tool_results(daemon, "exercise the plugin and inspect the node").await;
    let status = daemon
        .connect()
        .await
        .request(Command::Status {
            output: protocol::Output::Json,
        })
        .await
        .unwrap();
    assert!(status["plugins"].get("alpha").is_none());
    let requests = service.received_requests().await.unwrap();
    let request = requests
        .iter()
        .skip(requests_before)
        .find(|request| request.url.path() == "/chat/completions")
        .unwrap();
    let request: Value = serde_json::from_slice(&request.body).unwrap();
    assert!(
        request["tools"]
            .as_array()
            .unwrap()
            .iter()
            .all(|tool| tool["function"]["name"] != "alpha_echo")
    );
    daemon.stop().await;
    daemon.restart().await;
    let status = daemon
        .connect()
        .await
        .request(Command::Status {
            output: protocol::Output::Json,
        })
        .await
        .unwrap();
    assert!(status["plugins"].get("alpha").is_none());
    // Recreating the accepted source still acquires a new identity, even with identical bytes.
    daemon
        .connect()
        .await
        .request(FullNodeCommand::Rewind {
            output: protocol::Output::Json,
            arguments: enco_host::development::RewindArguments {
                registration: registration.into(),
                paths: Some(vec!["plugins/alpha".parse().unwrap()]),
                overwrite: false,
            },
        })
        .await
        .unwrap();
    let added = apply(daemon).await;
    assert_eq!(added["builds"][0]["reused"], true);
    assert_ne!(registered_plugin(&added).0, original);
}

/// The bytes the source directory was built into that an apply registered.
fn artifact_of(applied: &Value) -> String {
    let (_, change) = registered_plugin(applied);
    change["code"]["artifact"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn an_open_tool_schema_and_a_failed_probe_are_rejected_before_registration() {
    let server = MockServer::start().await;
    let mut daemon = Daemon::start(&server, "openai-compatible").await;
    let home = daemon.root.path().to_path_buf();
    support::link_cargo_caches(&home, "rejection");
    support::copy_directory(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/test-fixture"),
        &home.join("plugins/fixture"),
    );
    let source = home.join("plugins/fixture/src/lib.rs");
    let accepted = std::fs::read_to_string(&source).unwrap();
    let before = daemon
        .connect()
        .await
        .request(Command::Status {
            output: protocol::Output::Json,
        })
        .await
        .unwrap();
    // Forgetting `deny_unknown_fields` leaves the object open, which the subset rejects.
    let open = accepted.replace(
        "#[serde(deny_unknown_fields)]\nstruct Spin {}",
        "struct Spin {}",
    );
    std::fs::write(&source, open).unwrap();
    let rejected = rejected_apply(&daemon).await;
    assert!(
        rejected.contains(
            "tool fixture_spin schema: schema root: an object must set `additionalProperties` to false"
        ),
        "{rejected}"
    );
    std::fs::write(&source, accepted.replace(PROBE_ACCEPTED, PROBE_REJECTED)).unwrap();
    let rejected = rejected_apply(&daemon).await;
    assert!(rejected.contains("fixture probe rejected"), "{rejected}");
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
    for (name, unit) in before["plugins"].as_object().unwrap() {
        assert_eq!(after["plugins"][name]["running"], unit["running"]);
        assert_eq!(after["plugins"][name]["registered"], unit["registered"]);
    }
    daemon.stop().await;
}

const PROBE_ACCEPTED: &str = "        Ok(())";
const PROBE_REJECTED: &str = concat!(
    "        Err(types::Failure { code: \"plugin.contract\".into(), ",
    "message: \"fixture probe rejected\".into(), retryable: false })"
);

async fn rejected_apply(daemon: &Daemon) -> String {
    daemon
        .connect()
        .await
        .request(FullNodeCommand::Apply {
            output: protocol::Output::Json,
            reason: None,
        })
        .await
        .unwrap_err()
        .to_string()
}
