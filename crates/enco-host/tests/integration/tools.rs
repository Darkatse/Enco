#![expect(
    clippy::panic,
    clippy::unwrap_used,
    reason = "helpers outside #[test] functions fail the test by panicking"
)]
use crate::support::{home_at, open_secrets, secrets};
use enco_core::*;
use enco_host::native_tools;
use enco_kernel::{CallContext, Environment, Tool};
use std::{path::Path, sync::Arc, time::Duration};
use tokio_util::sync::CancellationToken;

/// The native tools of a node that registers no variable and has no secret open.
fn tools(node: NodeId) -> Vec<Arc<dyn Tool>> {
    native_tools(node, home_at(Path::new("/home/enco")), secrets(&[])).unwrap()
}

async fn call(working_dir: &WorkingDir, tool: &dyn Tool, args: serde_json::Value) -> Outcome {
    call_in(working_dir, Arc::default(), tool, args).await
}

/// Call `tool` as a Round that pinned `environment` does.
async fn call_in(
    working_dir: &WorkingDir,
    environment: Arc<Environment>,
    tool: &dyn Tool,
    args: serde_json::Value,
) -> Outcome {
    let serde_json::Value::Object(args) = args else {
        panic!("test arguments must be an object");
    };
    tool.call(
        CallContext {
            session: SessionRef {
                id: SessionId::new(),
                name: "main".parse().unwrap(),
            },
            node: None,
            working_dir: working_dir.clone(),
            environment,
            call: CallId::new(),
            cancel: CancellationToken::new(),
            result_budget: 16 * 1024,
        },
        args,
    )
    .await
}

fn find(tools: &[Arc<dyn Tool>], name: &str) -> Arc<dyn Tool> {
    tools
        .iter()
        .find(|t| t.spec().name == name)
        .cloned()
        .unwrap_or_else(|| panic!("missing {name}"))
}

#[tokio::test]
async fn edits_require_unique_matches_and_reads_observe_line_ranges() {
    let dir = tempfile::tempdir().unwrap();
    let working_dir = WorkingDir::new(NodeId::new(), dir.path().to_owned()).unwrap();
    let tools = tools(working_dir.node);
    let edit = find(&tools, "fs_edit");
    let read = find(&tools, "fs_read");
    let path = dir.path().join("note");
    std::fs::write(&path, "first\nsame\nsame\nlast\n").unwrap();
    let result = call(
        &working_dir,
        &*edit,
        serde_json::json!({ "path": "note", "old_string": "same", "new_string": "changed" }),
    )
    .await;
    assert!(matches!(result, Outcome::Failed { failure } if failure.code == code::TOOL_FAILED));
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "first\nsame\nsame\nlast\n"
    );
    let replaced = call(
        &working_dir,
        &*edit,
        serde_json::json!({
            "path": "note",
            "old_string": "same",
            "new_string": "changed",
            "replace_all": true,
        }),
    )
    .await;
    assert!(matches!(replaced, Outcome::Ok { .. }));
    let Outcome::Ok { value, .. } = call(
        &working_dir,
        &*read,
        serde_json::json!({ "path": "note", "offset": 3, "limit": 1 }),
    )
    .await
    else {
        panic!("read failed");
    };
    assert_eq!(
        value.as_str(),
        Some("[lines 3-3 of 4; continue at offset 4]\nchanged")
    );
}

#[tokio::test]
async fn shell_drains_both_pipes_preserves_exit_status_and_reports_timeout() {
    let dir = tempfile::tempdir().unwrap();
    let working_dir = WorkingDir::new(NodeId::new(), dir.path().to_owned()).unwrap();
    let shell = find(&tools(working_dir.node), "shell_exec");
    let Outcome::Ok { value, .. } = call(
        &working_dir,
        &*shell,
        serde_json::json!({ "command": "printf out; printf err >&2; exit 7" }),
    )
    .await
    else {
        panic!("nonzero exit is a result, not a failed invocation");
    };
    assert_eq!(
        value,
        serde_json::json!({ "exit_code": 7, "stdout": "out", "stderr": "err" })
    );
    let result = tokio::time::timeout(
        Duration::from_secs(5),
        call(
            &working_dir,
            &*shell,
            serde_json::json!({ "command": "exec sleep 60", "timeout_ms": 20 }),
        ),
    )
    .await
    .unwrap();
    assert!(matches!(result, Outcome::Unknown { failure } if failure.code == code::TIMEOUT));
}

#[tokio::test]
async fn nothing_of_a_command_runs_when_a_removal_in_it_would_take_away_what_stays() {
    let dir = tempfile::tempdir().unwrap();
    let at = |name: &str| dir.path().join(name);
    std::fs::create_dir(at("home")).unwrap();
    let working_dir = WorkingDir::new(NodeId::new(), dir.path().to_owned()).unwrap();
    let tools = native_tools(working_dir.node, home_at(&at("home")), secrets(&[])).unwrap();
    let shell = find(&tools, "shell_exec");
    // The command removes nothing even when it does run: its `rm` is a function that leaves a mark.
    let run = |variable: &str| {
        let home = at("home");
        let command = format!(
            "rm() {{ touch removed; }}; unset NOPE; touch began; rm -rf \"{variable}{}\"",
            home.display()
        );
        let shell = shell.clone();
        let working_dir = working_dir.clone();
        async move {
            let input = serde_json::json!({ "command": command });
            call(&working_dir, &*shell, input).await
        }
    };

    let Outcome::Failed { failure } = run("$NOPE").await else {
        panic!("the command ran");
    };
    assert_eq!(failure.code, code::TOOL_INVALID_ARGUMENTS);
    assert!(!at("began").exists(), "{}", failure.message);

    // Written as the refusal says, it does run, and stops at the variable.
    assert!(matches!(run("${NOPE:?}").await, Outcome::Ok { value, .. } if value["exit_code"] != 0));
    assert!(at("began").exists() && !at("removed").exists());
}

/// The program itself is Enco's, tested there; here one takes its place that says what it is told.
#[tokio::test]
async fn a_command_finds_the_stand_in_for_rm_first_and_it_is_told_what_is_protected() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let at = |name: &str| dir.path().join(name);
    let program = at("program");
    let says = "#!/bin/sh\nprintf '%s\\n' \"$1\" \"$ENCO_PROTECTED_DIRECTORIES\"\n";
    std::fs::write(&program, says).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let home = home_at(&at("home"));
    // It is put there again at every start.
    for _ in 0..2 {
        enco_host::stand_in::place(&home, &program).await.unwrap();
    }
    let working_dir = WorkingDir::new(NodeId::new(), dir.path().to_owned()).unwrap();
    let tools = native_tools(working_dir.node, home, secrets(&[])).unwrap();
    // Neither what is registered nor what the command sets changes it.
    let environment = Environment::from_document(
        &serde_json::json!({ "env": { "PATH": "/usr/bin:/bin", "ENCO_PROTECTED_DIRECTORIES": "none" } }),
        Scope::Space,
    )
    .unwrap();
    let command = "export HOME=/elsewhere ENCO_HOME=/elsewhere; rm a-file; echo \"$PATH\"";
    let input = serde_json::json!({ "command": command });
    let shell = find(&tools, "shell_exec");
    let Outcome::Ok { value, .. } =
        call_in(&working_dir, Arc::new(environment), &*shell, input).await
    else {
        panic!("the command ran");
    };
    let said: Vec<_> = value["stdout"].as_str().unwrap().lines().collect();
    let [given, told, path] = said[..] else {
        panic!("{value}");
    };
    assert_eq!(given, "a-file");
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(told).unwrap(),
        serde_json::json!({
            "user_home": std::env::home_dir(),
            "enco_home": at("home"),
            "working_dir": dir.path(),
        })
    );
    let first = at("home/.data/bin");
    assert_eq!(path, format!("{}:/usr/bin:/bin", first.display()));

    // Without a `PATH` the shell has one of its own.
    let environment = Environment::from_document(
        &serde_json::json!({ "env": { "PATH": { "secret": "absent" } } }),
        Scope::Space,
    )
    .unwrap();
    let input = serde_json::json!({ "command": "command -v rm; ls -d /" });
    let Outcome::Ok { value, .. } =
        call_in(&working_dir, Arc::new(environment), &*shell, input).await
    else {
        panic!("the command ran");
    };
    let found = format!("{}/rm\n/\n", first.display());
    assert_eq!(value["stdout"], found, "{value}");
}

#[tokio::test]
async fn a_command_gets_the_registered_variables_and_its_output_hides_the_secrets_among_them() {
    let dir = tempfile::tempdir().unwrap();
    let working_dir = WorkingDir::new(NodeId::new(), dir.path().to_owned()).unwrap();
    let store = secrets(&["service_token"]);
    let shell = find(
        &native_tools(working_dir.node, home_at(dir.path()), store.clone()).unwrap(),
        "shell_exec",
    );
    // `HOME` is inherited; naming a secret that is not open, it is taken away.
    let environment = Arc::new(
        Environment::from_document(
            &serde_json::json!({ "env": {
            "ENCO_TEST_TEXT": "registered text",
            "ENCO_TEST_TOKEN": { "secret": "service_token" },
            "HOME": { "secret": "absent" },
        } }),
            Scope::Space,
        )
        .unwrap(),
    );
    let run = async |command: &str| {
        let arguments = serde_json::json!({ "command": command });
        match call_in(&working_dir, environment.clone(), &*shell, arguments).await {
            Outcome::Ok { value, .. } => value,
            other => panic!("the command ran: {other:?}"),
        }
    };
    let told = r#"printf '%s|%s|%s|%s' "$ENCO_TEST_TEXT" "$ENCO_TEST_TOKEN" "${#ENCO_TEST_TOKEN}" "${HOME-none}"; printf '%s' "$ENCO_TEST_TOKEN" >&2"#;
    let value = run(told).await;
    // The value at version 1 is "value of service_token at 1", 27 bytes.
    assert_eq!(
        value,
        serde_json::json!({
            "exit_code": 0,
            "stdout": "registered text|[redacted:service_token]|27|none",
            "stderr": "[redacted:service_token]",
        })
    );

    // The limit on output falls inside the value: none of it shows.
    let cut = "head -c 1048570 /dev/zero | tr '\\0' a; printf '%s' \"$ENCO_TEST_TOKEN\"";
    let stdout = run(cut).await["stdout"].as_str().unwrap().to_owned();
    assert_eq!(
        stdout.trim_start_matches('a'),
        "[redac\n[truncated]",
        "{} bytes",
        stdout.len()
    );

    // A value the owner replaces reaches the next command of the same Round.
    store.send_replace(open_secrets(&[("service_token", 12)]));
    assert_eq!(
        run(told).await["stdout"],
        "registered text|[redacted:service_token]|28|none"
    );
}

#[tokio::test]
async fn background_command_returns_collected_output_after_shell_exit() {
    let dir = tempfile::tempdir().unwrap();
    let working_dir = WorkingDir::new(NodeId::new(), dir.path().to_owned()).unwrap();
    let shell = find(&tools(working_dir.node), "shell_exec");
    let result = tokio::time::timeout(
        Duration::from_secs(2),
        call(
            &working_dir,
            &*shell,
            serde_json::json!({
                "command": "sleep 30 & echo $! > background.pid; echo started",
                "timeout_ms": 3000,
            }),
        ),
    )
    .await;

    // Stop the test's background process even if the bounded return assertion fails.
    let pid = std::fs::read_to_string(dir.path().join("background.pid")).unwrap();
    let still_running = std::process::Command::new("kill")
        .args(["-TERM", pid.trim()])
        .status()
        .unwrap();
    assert!(still_running.success());
    let Outcome::Ok { value, .. } = result.expect("shell waited for the inherited pipes") else {
        panic!("the shell exited successfully");
    };
    assert_eq!(value["exit_code"], 0);
    assert_eq!(value["stdout"], "started\n");
    assert!(value["note"].as_str().is_some_and(|note| !note.is_empty()));
}

#[tokio::test]
async fn replacing_an_existing_file_preserves_executable_permissions() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let working_dir = WorkingDir::new(NodeId::new(), dir.path().to_owned()).unwrap();
    let tools = tools(working_dir.node);
    let path = dir.path().join("script.sh");
    std::fs::write(&path, "echo old\n").unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();

    for (name, args) in [
        (
            "fs_edit",
            serde_json::json!({"path": "script.sh", "old_string": "old", "new_string": "new"}),
        ),
        (
            "fs_write",
            serde_json::json!({"path": "script.sh", "content": "echo rewritten\n"}),
        ),
    ] {
        assert!(matches!(
            call(&working_dir, &*find(&tools, name), args).await,
            Outcome::Ok { .. }
        ));
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o755
        );
    }
}

#[tokio::test]
async fn writes_through_symlinks_preserve_the_link_and_update_its_target() {
    let dir = tempfile::tempdir().unwrap();
    let working_dir = WorkingDir::new(NodeId::new(), dir.path().to_owned()).unwrap();
    let tools = tools(working_dir.node);
    let target = dir.path().join("target.txt");
    let link = dir.path().join("link.txt");
    std::fs::write(&target, "old").unwrap();
    std::os::unix::fs::symlink("target.txt", &link).unwrap();
    let actual_path = std::fs::canonicalize(&target).unwrap();

    for (name, args, expected) in [
        (
            "fs_write",
            serde_json::json!({"path": "link.txt", "content": "new"}),
            "new",
        ),
        (
            "fs_edit",
            serde_json::json!({"path": "link.txt", "old_string": "new", "new_string": "edited"}),
            "edited",
        ),
    ] {
        let Outcome::Ok { value, .. } = call(&working_dir, &*find(&tools, name), args).await else {
            panic!("write through symlink failed");
        };
        assert_eq!(value["path"], serde_json::json!(actual_path));
        assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!(
            std::fs::read_link(&link).unwrap(),
            std::path::PathBuf::from("target.txt")
        );
        assert_eq!(std::fs::read_to_string(&target).unwrap(), expected);
    }
}

#[tokio::test]
async fn file_reads_return_images_and_reject_other_binary_content() {
    let dir = tempfile::tempdir().unwrap();
    let working_dir = WorkingDir::new(NodeId::new(), dir.path().to_owned()).unwrap();
    let read = find(&tools(working_dir.node), "fs_read");
    let image = b"\x89PNG\r\n\x1a\nimage bytes";
    std::fs::write(dir.path().join("image"), image).unwrap();
    let Outcome::Ok { value, images, .. } =
        call(&working_dir, &*read, serde_json::json!({ "path": "image" })).await
    else {
        panic!("image read failed");
    };
    assert_eq!(images, vec![image.to_vec()]);
    assert_eq!(value["path"], serde_json::json!(dir.path().join("image")));
    std::fs::write(dir.path().join("binary"), [0xff, 0xfe]).unwrap();
    let Outcome::Failed { failure } = call(
        &working_dir,
        &*read,
        serde_json::json!({ "path": "binary" }),
    )
    .await
    else {
        panic!("unsupported binary content was accepted");
    };
    assert!(
        failure
            .message
            .contains("UTF-8 text or a PNG, JPEG or WebP image")
    );
}

#[tokio::test]
async fn message_send_requires_content_and_reads_one_bounded_file() {
    let dir = tempfile::tempdir().unwrap();
    let working_dir = WorkingDir::new(NodeId::new(), dir.path().to_owned()).unwrap();
    let send = find(&tools(working_dir.node), "message_send");
    for args in [serde_json::json!({}), serde_json::json!({"text": " \n"})] {
        assert!(
            matches!(call(&working_dir, &*send, args).await, Outcome::Failed { failure }
            if failure.code == code::TOOL_INVALID_ARGUMENTS)
        );
    }
    assert!(matches!(
        call(&working_dir, &*send, serde_json::json!({"file": "missing"})).await,
        Outcome::Failed { failure } if failure.code == code::TOOL_FAILED
    ));

    let path = dir.path().join("report.pdf");
    std::fs::write(&path, b"report bytes").unwrap();
    let Outcome::Ok {
        outgoing: Some(outgoing),
        ..
    } = call(
        &working_dir,
        &*send,
        serde_json::json!({"text": "**Report**", "file": path}),
    )
    .await
    else {
        panic!("message was rejected");
    };
    assert_eq!(outgoing.text, "**Report**");
    assert_eq!(
        outgoing.file,
        Some(FileData {
            name: "report.pdf".into(),
            data: b"report bytes".to_vec(),
        })
    );

    std::fs::File::create(&path)
        .unwrap()
        .set_len(50_000_001)
        .unwrap();
    assert!(matches!(
        call(&working_dir, &*send, serde_json::json!({"file": "report.pdf"})).await,
        Outcome::Failed { failure } if failure.code == code::TOOL_FAILED && failure.message.contains("exceeds")
    ));
}

#[tokio::test]
async fn unavailable_working_directories_fail_relative_calls_without_blocking_absolute_paths() {
    let root = tempfile::tempdir().unwrap();
    let node = NodeId::new();
    let missing = root.path().join("missing");
    let file = root.path().join("not-directory");
    std::fs::write(&file, "file").unwrap();
    let attachment = root.path().join("attachment.txt");
    std::fs::write(&attachment, "attachment").unwrap();
    let tools = tools(node);
    for directory in [
        WorkingDir::new(node, missing.clone()).unwrap(),
        WorkingDir::new(node, file).unwrap(),
        WorkingDir::new(NodeId::new(), root.path().to_owned()).unwrap(),
    ] {
        for (name, args) in [
            ("fs_read", serde_json::json!({"path": "attachment.txt"})),
            (
                "fs_write",
                serde_json::json!({"path": "nested/file", "content": "must not be written"}),
            ),
            (
                "fs_edit",
                serde_json::json!({"path": "attachment.txt", "old_string": "attachment", "new_string": "changed"}),
            ),
            ("fs_list", serde_json::json!({"path": "."})),
            (
                "message_send",
                serde_json::json!({"file": "attachment.txt"}),
            ),
            ("shell_exec", serde_json::json!({"command": "pwd"})),
            (
                "shell_exec",
                serde_json::json!({"command": "pwd", "cwd": "."}),
            ),
        ] {
            let Outcome::Failed { failure } = call(&directory, &*find(&tools, name), args).await
            else {
                panic!("{name} used an unavailable working directory");
            };
            assert_eq!(failure.code, code::TOOL_FAILED);
            assert!(failure.message.contains(directory.path_str()));
        }
        assert!(
            !missing.exists(),
            "relative writes must not create the working directory"
        );
        for (name, args) in [
            ("fs_read", serde_json::json!({"path": attachment})),
            (
                "fs_write",
                serde_json::json!({"path": root.path().join("absolute.txt"), "content": "absolute"}),
            ),
            (
                "fs_edit",
                serde_json::json!({"path": root.path().join("absolute.txt"), "old_string": "absolute", "new_string": "edited"}),
            ),
            ("fs_list", serde_json::json!({"path": root.path()})),
            ("message_send", serde_json::json!({"file": attachment})),
            (
                "shell_exec",
                serde_json::json!({"command": "pwd", "cwd": root.path()}),
            ),
        ] {
            assert!(
                matches!(
                    call(&directory, &*find(&tools, name), args).await,
                    Outcome::Ok { .. }
                ),
                "{name} rejected an absolute path"
            );
        }
    }
}
