#![expect(
    clippy::panic,
    clippy::unwrap_used,
    reason = "helpers outside #[test] functions fail the test by panicking"
)]
use crate::support::{
    background_commands, home_at, open_secrets, open_store, secrets,
    sides::{pipe, within},
};
use enco_core::*;
use enco_host::native_tools;
use enco_kernel::{CallContext, Environment, Secrets, Tool};
use std::{
    fs::File,
    io::{BufRead, BufReader},
    path::Path,
    sync::Arc,
    time::Duration,
};
use tokio_util::sync::CancellationToken;

/// The native tools of `node`, which has no secret open, with its home at `home`.
async fn tools(node: NodeId, home: &Path) -> Vec<Arc<dyn Tool>> {
    tools_with(node, home, secrets(&[])).await
}

async fn tools_with(node: NodeId, home: &Path, secrets: Arc<dyn Secrets>) -> Vec<Arc<dyn Tool>> {
    std::fs::create_dir_all(home).unwrap();
    let store = Arc::new(open_store(home).await);
    let background = background_commands(&store, home);
    native_tools(node, home_at(home), secrets, background).unwrap()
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
                // The same for every call, as for the calls of one Session.
                id: "01ARZ3NDEKTSV4RRFFQ69G5FAV".parse().unwrap(),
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

/// What the model reads of `outcome`, which a call of `shell_exec` gave.
fn text(outcome: Outcome) -> String {
    match outcome {
        Outcome::Ok {
            value: serde_json::Value::String(text),
            ..
        } => text,
        other => panic!("the command ran: {other:?}"),
    }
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
    let tools = tools(working_dir.node, &dir.path().join("home")).await;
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
async fn a_command_gives_its_exit_code_and_what_it_wrote_to_both_streams_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let working_dir = WorkingDir::new(NodeId::new(), dir.path().to_owned()).unwrap();
    let shell = find(
        &tools(working_dir.node, &dir.path().join("home")).await,
        "shell_exec",
    );
    let command = "for n in 1 2 3; do echo out $n; echo err $n >&2; done; exit 7";
    let input = serde_json::json!({ "command": command });
    // A nonzero exit is a result, not a failed invocation.
    assert_eq!(
        text(call(&working_dir, &*shell, input).await),
        "Exit code 7.\n\nout 1\nerr 1\nout 2\nerr 2\nout 3\nerr 3\n"
    );
}

#[tokio::test]
async fn nothing_of_a_command_runs_when_a_removal_in_it_would_take_away_what_stays() {
    let dir = tempfile::tempdir().unwrap();
    let at = |name: &str| dir.path().join(name);
    std::fs::create_dir(at("home")).unwrap();
    let working_dir = WorkingDir::new(NodeId::new(), dir.path().to_owned()).unwrap();
    let tools = tools(working_dir.node, &at("home")).await;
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
    let ran = text(run("${NOPE:?}").await);
    assert!(
        ran.starts_with("Exit code ") && !ran.starts_with("Exit code 0."),
        "{ran}"
    );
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
    std::fs::create_dir(at("home")).unwrap();
    let home = home_at(&at("home"));
    // It is put there again at every start.
    for _ in 0..2 {
        enco_host::stand_in::place(&home, &program).await.unwrap();
    }
    let working_dir = WorkingDir::new(NodeId::new(), dir.path().to_owned()).unwrap();
    let tools = tools(working_dir.node, &at("home")).await;
    // Neither what is registered nor what the command sets changes it.
    let environment = Environment::from_document(
        &serde_json::json!({ "env": { "PATH": "/usr/bin:/bin", "ENCO_PROTECTED_DIRECTORIES": "none" } }),
        Scope::Space,
    )
    .unwrap();
    let command = "export HOME=/elsewhere ENCO_HOME=/elsewhere; rm a-file; echo \"$PATH\"";
    let input = serde_json::json!({ "command": command });
    let shell = find(&tools, "shell_exec");
    let ran = text(call_in(&working_dir, Arc::new(environment), &*shell, input).await);
    let said: Vec<_> = ran.lines().collect();
    let ["Exit code 0.", "", given, told, path] = said[..] else {
        panic!("{ran}");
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
    let ran = text(call_in(&working_dir, Arc::new(environment), &*shell, input).await);
    assert_eq!(ran, format!("Exit code 0.\n\n{}/rm\n/\n", first.display()));
}

#[tokio::test]
async fn a_command_gets_the_registered_variables_and_its_output_hides_the_secrets_among_them() {
    let dir = tempfile::tempdir().unwrap();
    let working_dir = WorkingDir::new(NodeId::new(), dir.path().to_owned()).unwrap();
    let store = secrets(&["service_token"]);
    let shell = find(
        &tools_with(working_dir.node, dir.path(), store.clone()).await,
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
        text(call_in(&working_dir, environment.clone(), &*shell, arguments).await)
    };
    let told = r#"printf '%s|%s|%s|%s' "$ENCO_TEST_TEXT" "$ENCO_TEST_TOKEN" "${#ENCO_TEST_TOKEN}" "${HOME-none}"; printf '|%s' "$ENCO_TEST_TOKEN" >&2"#;
    // The value at version 1 is "value of service_token at 1", 27 bytes.
    assert_eq!(
        run(told).await,
        "Exit code 0.\n\nregistered text|[redacted:service_token]|27|none|[redacted:service_token]"
    );

    // What is left out of the middle of long output begins inside the value: none of it shows.
    let cut = "head -c 1048570 /dev/zero | tr '\\0' a; printf '%s' \"$ENCO_TEST_TOKEN\"; head -c 1048580 /dev/zero | tr '\\0' b";
    let ran = run(cut).await;
    let (_, written) = ran.split_once("\n\n").unwrap();
    assert_eq!(
        written.trim_matches(['a', 'b']),
        "[redac\n[truncated: 22 bytes are left out here]\n",
        "{} bytes",
        written.len()
    );

    // A value the owner replaces reaches the next command of the same Round.
    store.send_replace(open_secrets(&[("service_token", 12)]));
    assert_eq!(
        run(told).await,
        "Exit code 0.\n\nregistered text|[redacted:service_token]|28|none|[redacted:service_token]"
    );
}

/// What a command writes that goes on is whole and holds no secret at any time, and the end that is
/// shown is the real one, however much came before.
#[tokio::test]
async fn a_command_that_goes_on_shows_its_real_end_and_no_secret() {
    let dir = tempfile::tempdir().unwrap();
    let at = |name: &str| dir.path().join(name);
    let working_dir = WorkingDir::new(NodeId::new(), dir.path().to_owned()).unwrap();
    let secrets = secrets(&["service_token"]);
    let tools = tools_with(working_dir.node, &at("home"), secrets).await;
    let environment = Environment::from_document(
        &serde_json::json!({ "env": { "TOKEN": { "secret": "service_token" } } }),
        Scope::Space,
    )
    .unwrap();
    pipe(&at("alive"));
    pipe(&at("go"));
    // The secret comes in two parts, before the wait is over and after, and so does a character.
    let command = r#"exec 3> alive
        head -c 1100000 /dev/zero | tr '\0' a; printf 'waiting %.9s' "$TOKEN"; read line < go
        printf '%s \303' "${TOKEN#?????????}"; printf '\251\n'; echo up >&3; read line < go"#;
    let input = serde_json::json!({ "command": command, "wait_ms": 1000 });
    let shell_exec = find(&tools, "shell_exec");
    let left = call_in(&working_dir, Arc::new(environment), &*shell_exec, input);
    let alive = at("alive");
    let alive = within(move || BufReader::new(File::open(alive).unwrap()));
    let (left, mut alive) = tokio::join!(left, alive);
    let Outcome::Ok {
        value,
        background: Some(command),
        ..
    } = left
    else {
        panic!("the command goes on: {left:?}");
    };
    let (about, output) = value.as_str().unwrap().split_once("\n\n").unwrap();
    assert!(output.len() <= 4096, "{} bytes", output.len());
    assert_eq!(output.trim_start_matches('a'), "waiting ");

    let go = at("go");
    within(move || std::fs::write(go, "\n").unwrap()).await;
    within(move || assert_eq!(alive.read_line(&mut String::new()).unwrap(), 3)).await;
    let id = about
        .split_once("with the id ")
        .unwrap()
        .1
        .split('.')
        .next();
    let input = serde_json::json!({ "id": id });
    let stopped = call(&working_dir, &*find(&tools, "shell_stop"), input).await;
    assert!(matches!(stopped, Outcome::Ok { .. }), "{stopped:?}");
    let file = home_at(&at("home")).expand(&command.output_file);
    let file = std::fs::read_to_string(file).unwrap();
    assert_eq!(
        file.len(),
        1_100_000 + "waiting [redacted:service_token] é\n".len()
    );
    assert_eq!(
        file.trim_start_matches('a'),
        "waiting [redacted:service_token] é\n"
    );
}

/// No command goes on whose output could not be seen.
#[tokio::test]
async fn a_command_without_a_file_for_its_output_is_killed() {
    let dir = tempfile::tempdir().unwrap();
    let at = |name: &str| dir.path().join(name);
    let working_dir = WorkingDir::new(NodeId::new(), dir.path().to_owned()).unwrap();
    let tools = tools(working_dir.node, &at("home")).await;
    std::fs::create_dir_all(at("home/.data")).unwrap();
    std::fs::write(at("home/.data/commands"), "in the way").unwrap();
    pipe(&at("alive"));
    pipe(&at("never"));
    let input =
        serde_json::json!({ "command": "exec 3> alive; read line < never", "wait_ms": 1000 });
    let shell_exec = find(&tools, "shell_exec");
    let left = call(&working_dir, &*shell_exec, input);
    let alive = at("alive");
    let gone = within(move || std::fs::read(alive).unwrap());
    let (left, _) = tokio::join!(left, gone);
    assert!(matches!(left, Outcome::Unknown { failure } if failure.code == code::TOOL_FAILED));
}

#[tokio::test]
async fn background_command_returns_collected_output_after_shell_exit() {
    let dir = tempfile::tempdir().unwrap();
    let working_dir = WorkingDir::new(NodeId::new(), dir.path().to_owned()).unwrap();
    let shell = find(
        &tools(working_dir.node, &dir.path().join("home")).await,
        "shell_exec",
    );
    let result = tokio::time::timeout(
        Duration::from_secs(2),
        call(
            &working_dir,
            &*shell,
            serde_json::json!({
                "command": "sleep 30 & echo $! > background.pid; echo started",
                "wait_ms": 3000,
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
    let ran = text(result.expect("shell waited for the inherited pipe"));
    let (about, output) = ran.split_once("\n\n").unwrap();
    assert_eq!(output, "started\n");
    // It says more than the exit code: that something still runs.
    assert!(about.starts_with("Exit code 0. "), "{about}");
}

#[tokio::test]
async fn replacing_an_existing_file_preserves_executable_permissions() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let working_dir = WorkingDir::new(NodeId::new(), dir.path().to_owned()).unwrap();
    let tools = tools(working_dir.node, &dir.path().join("home")).await;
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
    let tools = tools(working_dir.node, &dir.path().join("home")).await;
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
    let read = find(
        &tools(working_dir.node, &dir.path().join("home")).await,
        "fs_read",
    );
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
    let send = find(
        &tools(working_dir.node, &dir.path().join("home")).await,
        "message_send",
    );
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
    let tools = tools(node, &root.path().join("home")).await;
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
