//! `enco` called as `rm`. The real `rm` is never in `PATH` here, and every path is in a directory of
//! the test's own: a program that only says what it is given takes the real one's place.
#![expect(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "helpers outside #[test] functions fail the test by panicking"
)]
use crate::{protocol::FullNodeCommand, support::*};
use enco_core::EventId;
use serde_json::json;
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    time::Duration,
};
use wiremock::{Mock, MockServer, matchers::path};

/// The working directory, with a directory for the stand-in and one for the real `rm` beside it.
struct Machine {
    directory: tempfile::TempDir,
}

impl Machine {
    fn new() -> Self {
        let machine = Self {
            directory: tempfile::tempdir().unwrap(),
        };
        for path in [
            "stand-in",
            "real",
            "owner/docs",
            "owner/.enco/.data",
            "other/.enco",
            "notes/a",
            "notes/b",
            // Named like an option, which it is not behind `--`.
            "notes/-report",
            "notes/more/c",
        ] {
            fs::create_dir_all(machine.at(path)).unwrap();
        }
        symlink(env!("CARGO_BIN_EXE_enco"), machine.at("stand-in/rm")).unwrap();
        script(
            &machine.at("real/rm"),
            r#"printf '[%s]' "${0##*/}" "$@"; exit 3"#,
        );
        machine
    }

    fn at(&self, path: &str) -> PathBuf {
        self.directory.path().join(path)
    }

    /// What `command` comes to with the stand-in before the real `rm`.
    async fn run(&self, command: &str) -> Output {
        self.run_in(&["stand-in", "real"], command).await
    }

    /// What `command` comes to in the working directory, where `shell_exec` starts it, with the
    /// directories of `path` in `PATH`. An empty one stands for the current directory.
    async fn run_in(&self, path: &[&str], command: &str) -> Output {
        let protected = json!({
            "user_home": self.at("owner"),
            "enco_home": self.at("owner/.enco"),
            "working_dir": self.at("notes"),
        });
        let path = path.iter().map(|directory| match *directory {
            "" => PathBuf::new(),
            directory => self.at(directory),
        });
        let shell = tokio::process::Command::new("/bin/sh")
            .args(["-c", command])
            .current_dir(self.at("notes"))
            .env("PATH", std::env::join_paths(path).unwrap())
            .env("HOME", self.at("owner"))
            .env("ENCO_HOME", self.at("owner/.enco"))
            .env("ENCO_PROTECTED_DIRECTORIES", protected.to_string())
            .process_group(0)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let group = format!("-{}", shell.id().unwrap());
        let output = tokio::time::timeout(Duration::from_secs(30), shell.wait_with_output()).await;
        if output.is_err() {
            // Stand-ins that call each other would go on after the test.
            let kill = Command::new("kill").args(["-KILL", "--", &group]).status();
            assert!(kill.unwrap().success());
        }
        output.expect("the command ends").unwrap()
    }
}

fn script(path: &Path, body: &str) {
    fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

#[tokio::test]
async fn the_real_rm_gets_the_same_arguments_and_gives_its_own_result() {
    let machine = Machine::new();
    let output = machine
        .run(r#"rm -f "a file" "" "$(printf '\377')" more/*"#)
        .await;
    assert_eq!(output.stdout, b"[rm][-f][a file][][\xff][more/c]");
    assert_eq!(output.stderr, b"");
    assert_eq!(output.status.code(), Some(3));

    script(
        &machine.at("real/rm"),
        "while read -r line; do echo \"$line\"; done",
    );
    let output = machine.run("echo yes | rm -i a").await;
    assert_eq!(output.stdout, b"yes\n");
    assert_eq!(output.status.code(), Some(0));

    // A program sees the name it is called by, and a script does not: a shell can say it.
    fs::remove_file(machine.at("real/rm")).unwrap();
    symlink("/bin/sh", machine.at("real/rm")).unwrap();
    assert_eq!(machine.run("rm -c 'echo $0'").await.stdout, b"rm\n");
}

#[tokio::test]
async fn a_removal_of_what_stays_is_refused_wherever_it_comes_from() {
    let machine = Machine::new();
    script(
        &machine.at("clean"),
        "unset NOPE; rm -rf \"$NOPE\"* && echo done",
    );
    let everything = "the paths given to `rm` are together everything in the working directory";
    for (command, why) in [
        ("cd nowhere; rm -rf *", everything),
        ("cd nowhere; rm -rf -- *", everything),
        ("../clean", everything),
        ("rm -rf ../notes", "`../notes` is the working directory"),
        ("rm -rf ~/.enco", "is the Enco home"),
        // What the command makes of these is not what is protected.
        (
            "owner=$HOME HOME=/elsewhere; rm -rf \"$owner\"",
            "is the user's home directory",
        ),
        (
            "home=$ENCO_HOME; export ENCO_HOME=/elsewhere; rm -rf \"$home\"",
            "is the Enco home",
        ),
    ] {
        let output = machine.run(command).await;
        assert_eq!(output.stdout, b"", "{command}");
        let said = String::from_utf8(output.stderr).unwrap();
        let last = said.lines().last().unwrap();
        assert!(
            last.starts_with("rm: nothing was removed: "),
            "{command}: {said}"
        );
        assert!(last.contains(why), "{command}: {said}");
        assert_eq!(output.status.code(), Some(1), "{command}");
    }
    let elsewhere = machine.at("other").display().to_string();
    for command in [
        "cd more && rm -rf *".to_owned(),
        format!("export HOME='{elsewhere}'; rm -rf ~"),
        format!("export ENCO_HOME='{elsewhere}/.enco'; rm -rf \"$ENCO_HOME\""),
        // Not from a command of the Agent then.
        "unset ENCO_PROTECTED_DIRECTORIES; rm -rf ~".to_owned(),
    ] {
        let output = machine.run(&command).await;
        assert_eq!(output.status.code(), Some(3), "{command}: {output:?}");
    }
}

/// The real `rm` is the one that the shell finds when no stand-in is in `PATH`.
#[tokio::test]
async fn whatever_else_is_in_path_the_stand_in_gives_way_to_the_rm_that_was_there() {
    let machine = Machine::new();
    script(&machine.at("real/rm"), "echo real");
    // In the working directory, which an empty entry stands for.
    script(&machine.at("notes/rm"), "echo here");
    for (path, content) in [("no-program/rm", "text"), ("directory/rm/x", "")] {
        fs::create_dir_all(machine.at(path).parent().unwrap()).unwrap();
        fs::write(machine.at(path), content).unwrap();
    }
    // The same program at another path is another version, which does not take this one for itself.
    let versions = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let version = versions.path().join("enco");
    fs::hard_link(env!("CARGO_BIN_EXE_enco"), &version).unwrap();
    fs::create_dir(machine.at("other-stand-in")).unwrap();
    symlink(version, machine.at("other-stand-in/rm")).unwrap();

    for (path, found) in [
        (&["stand-in", "no-program", "real"][..], "real"),
        (&["no-program", "stand-in", "directory", "real"], "real"),
        (&["stand-in", "real", "stand-in"], "real"),
        (&["stand-in", "", "real"], "here"),
        (&["stand-in", "other-stand-in", "real"], "real"),
        (
            &[
                "other-stand-in",
                "stand-in",
                "other-stand-in",
                "real",
                "stand-in",
            ],
            "real",
        ),
    ] {
        let others = path
            .iter()
            .filter(|directory| !directory.ends_with("stand-in"));
        let others: Vec<_> = others.copied().collect();
        let real = machine.run_in(&others, "rm a").await;
        assert_eq!(real.stdout, format!("{found}\n").into_bytes(), "{path:?}");
        assert_eq!(machine.run_in(path, "rm a").await, real, "{path:?}");
    }
}

#[tokio::test]
async fn a_stand_in_that_cannot_do_its_part_says_so_and_removes_nothing() {
    let machine = Machine::new();
    for (command, why) in [
        (
            "ENCO_PROTECTED_DIRECTORIES=none rm a",
            "ENCO_PROTECTED_DIRECTORIES, which Enco sets, cannot be read",
        ),
        (
            "PATH=${PATH%%:*}; rm a",
            "start the real `rm`: No such file",
        ),
    ] {
        let output = machine.run(command).await;
        let said = String::from_utf8(output.stderr).unwrap();
        assert!(
            said.starts_with("rm: nothing was removed: "),
            "{command}: {said}"
        );
        assert!(said.contains(why), "{command}: {said}");
        assert_eq!(
            (output.stdout, output.status.code()),
            (vec![], Some(1)),
            "{command}"
        );
    }
}

#[tokio::test]
async fn a_command_of_the_agent_finds_the_stand_in_that_the_daemon_put_in_the_home() {
    let server = MockServer::start().await;
    embeddings(&server).await;
    Mock::given(path("/chat/completions"))
        .respond_with(|request: &wiremock::Request| {
            let body: serde_json::Value = serde_json::from_slice(&request.body).unwrap();
            let messages = body["messages"].as_array().unwrap();
            if messages.iter().any(|message| message["role"] == "tool") {
                return response(json!({ "role": "assistant", "content": "done" }), "stop");
            }
            let command = "touch a b; (cd nowhere; rm -rf *) 2> ../refused; rm -rf a > ../real";
            let arguments = json!({ "command": command });
            response(tool_message("clean", "shell_exec", arguments), "tool_calls")
        })
        .mount(&server)
        .await;
    let daemon = Daemon::start(&server, "openai-compatible").await;
    let at = |path: &str| daemon.root.path().join(path);
    // The first directory in the daemon's `PATH`.
    script(&at("test-bin/rm"), r#"echo "$@""#);
    let mut client = daemon.connect().await;
    client.subscribe("main").await.unwrap();
    let send = FullNodeCommand::Send {
        files: Vec::new(),
        session: "main".into(),
        text: "clean up".into(),
        event_id: EventId::new(),
        subscribe: false,
    };
    client.send(send).await.unwrap();
    finish(&mut client).await;
    assert_eq!(fs::read_to_string(at("real")).unwrap(), "-rf a\n");
    let refused = fs::read_to_string(at("refused")).unwrap();
    assert!(
        refused.contains("rm: nothing was removed: the paths given to `rm` are together everything in the working directory"),
        "{refused}"
    );
}
