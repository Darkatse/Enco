//! A path in the home is written into the conversation starting with `$ENCO_HOME`, and every tool
//! argument that takes a path, and every command, reads it as this node's home. Both read `~` as
//! the same directory too.
#![expect(
    clippy::unwrap_used,
    reason = "helpers outside #[test] functions fail the test by panicking"
)]
use crate::support::*;
use enco_core::*;
use enco_host::FullNodeStore;
use enco_kernel::*;
use serde_json::json;
use std::{path::Path, sync::Arc};

/// How each tool call `kernel` settled in one Run of `main` ended, with what the model read, in
/// call order.
async fn settled(kernel: &Kernel) -> Vec<(Settlement, String)> {
    let session = kernel.open_session("main").await.unwrap();
    let mut events = kernel.subscribe(session.id).await.unwrap();
    kernel
        .submit(session.id, EventId::new(), "go".into(), Vec::new())
        .await
        .unwrap();
    let log = finish(&mut events).await;
    log.into_iter()
        .filter_map(|entry| match entry.body {
            EntryBody::ToolCallSettled {
                result: StoredOutcome {
                    outcome, content, ..
                },
                ..
            } => Some((outcome, content)),
            _ => None,
        })
        .collect()
}

async fn started(root: &Path, provider: Arc<ScriptedProvider>) -> (Kernel, Arc<FullNodeStore>) {
    kernel_configured(root, provider, configuration(), vec![], |_| {}).await
}

#[tokio::test]
async fn every_argument_that_takes_a_path_reads_the_home_from_its_variable() {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(root.path().join("plugins")).unwrap();
    std::fs::write(root.path().join("notes.md"), "old text").unwrap();
    let edit = json!({"path": "$ENCO_HOME/notes.md", "old_string": "old", "new_string": "new"});
    let child = json!({
        "to": "research",
        "profile": "default",
        "text": "look",
        "working_dir": "$ENCO_HOME/plugins",
    });
    let by_turn = [
        (
            "fs_write",
            json!({"path": "$ENCO_HOME/written.md", "content": "written"}),
        ),
        ("fs_edit", edit),
        ("fs_read", json!({"path": "$ENCO_HOME/notes.md"})),
        ("fs_list", json!({"path": "$ENCO_HOME"})),
        (
            "shell_exec",
            json!({"command": "pwd -P", "cwd": "$ENCO_HOME/plugins"}),
        ),
        (
            "shell_exec",
            json!({"command": "cat \"$ENCO_HOME/written.md\""}),
        ),
        ("message_send", json!({"file": "$ENCO_HOME/written.md"})),
        (
            "shell_exec",
            json!({"command": "test \"$(pwd -P)\" = \"$(cd ~ && pwd -P)\" && echo same", "cwd": "~"}),
        ),
        ("session_send", child),
    ];
    // Each call has a Round of its own, since a call may read what the one before it wrote.
    let turns = by_turn.map(|(tool, args)| calls(vec![call(tool, &args.to_string())]));
    let answers = std::iter::repeat_with(|| reply("done")).take(4);
    let provider = ScriptedProvider::new(turns.into_iter().chain(answers).collect());
    let (kernel, store) = started(root.path(), provider).await;

    let results = settled(&kernel).await;
    assert_eq!(results.len(), 9);
    for (outcome, content) in &results {
        assert_eq!(*outcome, Settlement::Ok, "{content}");
    }
    let home = root.path().canonicalize().unwrap();
    assert!(results[2].1.contains("new text"));
    assert!(results[3].1.contains("notes.md"));
    assert!(
        results[4]
            .1
            .contains(home.join("plugins").to_str().unwrap())
    );
    assert!(results[5].1.contains("written"));
    let known = records_here(&store).await;
    let child = known
        .iter()
        .find(|session| session.parent.is_some())
        .unwrap();
    assert_eq!(child.working_dir.path(), root.path().join("plugins"));
    assert!(results[7].1.contains("same"), "{}", results[7].1);
    // Nothing took the variable for the name of a directory.
    assert!(!root.path().join("workspace/$ENCO_HOME").exists());
    kernel.shutdown().await.unwrap();
}

#[tokio::test]
async fn an_overlong_result_and_an_image_are_named_by_a_path_that_every_node_can_read() {
    let png = include_bytes!("../../../enco-kernel/src/image/probe.png");
    let root = tempfile::tempdir().unwrap();
    let print = json!({"command": "head -c 60000 /dev/zero | tr '\\0' x"});
    let provider = ScriptedProvider::new(vec![
        calls(vec![
            call("shell_exec", &print.to_string()),
            call("fs_read", r#"{"path":"picture.png"}"#),
        ]),
        reply("done"),
    ]);
    let (kernel, _) = started(root.path(), provider).await;
    std::fs::write(root.path().join("workspace/picture.png"), png).unwrap();

    let results = settled(&kernel).await;
    let named = |content: &str| {
        let start = content.find("$ENCO_HOME/").unwrap();
        let path = content[start..].split([';', ']']).next().unwrap();
        std::fs::read(home_at(root.path()).expand(path)).unwrap()
    };
    let [(_, printed), (_, picture)] = &results[..] else {
        panic!("two calls settled: {results:?}")
    };
    assert!(named(printed).len() > 60_000);
    assert_eq!(named(picture), png);
    let data = root.path().join(".data").display().to_string();
    for content in [printed, picture] {
        assert!(!content.contains(&data), "{content}");
    }
    kernel.shutdown().await.unwrap();
}
