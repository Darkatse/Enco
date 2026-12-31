//! Unit baselines, home following across nodes, registration premise and conflict resolution.
use crate::support::{
    space::{self, apply, home_followed, write_configuration},
    *,
};
use enco_core::*;
use enco_host::{
    development::*,
    status::{AttentionKind, CallStep, OwnerAction, Step},
};
use enco_kernel::*;
use std::path::Path;
use tokio_util::sync::CancellationToken;

const ALPHA_V1: &[u8] = b"alpha v1";
const ALPHA_V2: &[u8] = b"alpha v2";
const FIXTURE_CUSTOM: &[u8] = b"fixture takeover";

fn loads(node: &space::Node, bytes: &[u8]) {
    let provider = ScriptedProvider::new(vec![]);
    node.runtime
        .insert(bytes, fixture(provider.clone(), provider));
}

/// A joined node starts from an empty home (no pre-written `config.toml`), automatically follows
/// `config.toml`, plugin source directories and standing instructions, and moves an unedited
/// plugin directory with a remote rename while preserving ignored files and unchanged files.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_joined_node_starts_empty_and_follows_edits_removals_and_renames() {
    let mesh = Mesh::default();
    let provider = ScriptedProvider::new(vec![]);
    let first = space::founded(&mesh, provider.clone()).await;
    loads(&first, ALPHA_V1);
    loads(&first, ALPHA_V2);

    let alpha_dir = first.root().join("plugins/alpha");
    std::fs::create_dir_all(&alpha_dir).unwrap();
    std::fs::write(alpha_dir.join(".gitignore"), "target/\n").unwrap();
    std::fs::write(alpha_dir.join("kept.rs"), b"pub const KEPT: u8 = 1;\n").unwrap();
    std::fs::write(alpha_dir.join("changed.rs"), b"pub const V: u8 = 1;\n").unwrap();
    retain_build(first.root(), &first.store, &alpha_dir, ALPHA_V1).await;
    std::fs::write(first.root().join("AGENTS.md"), "Initial guide.\n").unwrap();
    apply(&first).await;

    let second_home = tempfile::tempdir().unwrap();
    space::join(&mesh, &first, second_home.path(), "second").await;
    assert!(!second_home.path().join("config.toml").exists());
    let runtime = factory_runtime(fixture(provider.clone(), provider.clone()));
    for bytes in [ALPHA_V1, ALPHA_V2] {
        runtime.insert(bytes, fixture(provider.clone(), provider.clone()));
    }
    let second = space::start_with(&mesh, second_home, runtime).await;

    assert!(second.root().join("config.toml").exists());
    assert_eq!(
        std::fs::read_to_string(second.root().join("AGENTS.md")).unwrap(),
        "Initial guide.\n"
    );
    assert_eq!(
        std::fs::read(second.root().join("plugins/alpha/changed.rs")).unwrap(),
        b"pub const V: u8 = 1;\n"
    );

    // Put an ignored file in `second`'s `plugins/alpha/target/`; only a real directory rename
    // moves it cleanly when `first` renames `alpha` to `beta`.
    let ignored = second.root().join("plugins/alpha/target/cache.bin");
    std::fs::create_dir_all(ignored.parent().unwrap()).unwrap();
    std::fs::write(&ignored, b"cached build artifact").unwrap();

    first
        .development
        .rename(
            first.kernel.registry(),
            &"alpha".parse().unwrap(),
            &"beta".parse().unwrap(),
            Initiator::Owner { reason: None },
            &CancellationToken::new(),
        )
        .await
        .unwrap();
    let beta_dir = first.root().join("plugins/beta");
    std::fs::write(beta_dir.join("changed.rs"), b"pub const V: u8 = 2;\n").unwrap();
    retain_build(first.root(), &first.store, &beta_dir, ALPHA_V2).await;
    std::fs::remove_file(first.root().join("AGENTS.md")).unwrap();
    apply(&first).await;

    home_followed(&second, &first).await;
    assert!(!second.root().join("plugins/alpha").exists());
    assert_eq!(
        std::fs::read(second.root().join("plugins/beta/target/cache.bin")).unwrap(),
        b"cached build artifact"
    );
    assert_eq!(
        std::fs::read(second.root().join("plugins/beta/kept.rs")).unwrap(),
        b"pub const KEPT: u8 = 1;\n"
    );
    assert_eq!(
        std::fs::read(second.root().join("plugins/beta/changed.rs")).unwrap(),
        b"pub const V: u8 = 2;\n"
    );
    assert!(!second.root().join("AGENTS.md").exists());
    let status = second.status().await;
    assert!(status.attention().is_empty());
    assert_eq!(status.development.configuration.home, HomeState::Registered);
    assert_eq!(
        status.development.plugins["beta"].home.code,
        Some(HomeState::Registered)
    );

    second.stop().await;
    first.stop().await;
}

/// Home following never touches `node/` or units with local drafts (including text-only comment
/// edits), and a plugin directory left half-written resumes cleanly on the next pass.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn home_following_preserves_node_intent_and_drafts_and_resumes_partial_writes() {
    let provider = ScriptedProvider::new(vec![]);
    let (mesh, first, second) = space::two_nodes(provider.clone(), provider.clone()).await;
    for node in [&first, &second] {
        loads(node, ALPHA_V1);
        loads(node, ALPHA_V2);
    }

    // Register initial plugin and instructions, let `second` follow them.
    let dir = first.root().join("plugins/gamma");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.rs"), b"a1").unwrap();
    std::fs::write(dir.join("b.rs"), b"b1").unwrap();
    retain_build(first.root(), &first.store, &dir, ALPHA_V1).await;
    std::fs::write(first.root().join("AGENTS.md"), "Shared guide.\n").unwrap();
    apply(&first).await;
    home_followed(&second, &first).await;

    // On `second`: write `node/` files, a text-only comment edit to `config.toml`, and a draft in
    // `AGENTS.md`.
    std::fs::create_dir_all(second.root().join("node")).unwrap();
    std::fs::write(
        second.root().join("node/config.toml"),
        "[env]\nLOCAL = \"1\"\n",
    )
    .unwrap();
    std::fs::write(second.root().join("node/README.md"), "Node notes.\n").unwrap();
    let commented = format!(
        "# local comment\n{}",
        std::fs::read_to_string(second.root().join("config.toml")).unwrap()
    );
    std::fs::write(second.root().join("config.toml"), &commented).unwrap();
    std::fs::write(second.root().join("AGENTS.md"), "Local draft guide.\n").unwrap();

    // Register a new profile instruction on `first` and let `second` follow.
    std::fs::create_dir_all(first.root().join("profiles")).unwrap();
    std::fs::write(first.root().join("profiles/default.md"), "Profile guide.\n").unwrap();
    apply(&first).await;
    home_followed(&second, &first).await;

    assert_eq!(
        std::fs::read_to_string(second.root().join("profiles/default.md")).unwrap(),
        "Profile guide.\n"
    );
    assert_eq!(
        std::fs::read_to_string(second.root().join("node/config.toml")).unwrap(),
        "[env]\nLOCAL = \"1\"\n"
    );
    assert_eq!(
        std::fs::read_to_string(second.root().join("node/README.md")).unwrap(),
        "Node notes.\n"
    );
    assert_eq!(
        std::fs::read_to_string(second.root().join("config.toml")).unwrap(),
        commented
    );
    assert_eq!(
        std::fs::read_to_string(second.root().join("AGENTS.md")).unwrap(),
        "Local draft guide.\n"
    );

    // Simulate a half-written directory after a crash mid-follow: `a.rs` already at v2 while
    // `b.rs` is still at v1 baseline; restarting `second` finishes writing `b.rs` without
    // treating `plugins/gamma` as a draft.
    let second_runtime = second.runtime.clone();
    let second_home = second.stop().await;
    std::fs::write(dir.join("a.rs"), b"a2").unwrap();
    std::fs::write(dir.join("b.rs"), b"b2").unwrap();
    retain_build(first.root(), &first.store, &dir, ALPHA_V2).await;
    let reg_v2 = apply(&first).await.registered().unwrap();
    let Some(CodeChoice::Directory(directory)) = reg_v2.given()[0].code else {
        panic!("expected directory origin");
    };
    let manifest_bytes = first.store.get_blob(&directory.tree).await.unwrap();
    let second_blobs = second_home.path().join("blobs");
    let manifest_dest = enco_host::blob_path(&second_blobs, &directory.tree);
    std::fs::create_dir_all(manifest_dest.parent().unwrap()).unwrap();
    std::fs::write(manifest_dest, manifest_bytes).unwrap();
    std::fs::write(second_home.path().join("plugins/gamma/a.rs"), b"a2").unwrap();

    let second = space::start_with(&mesh, second_home, second_runtime).await;
    home_followed(&second, &first).await;
    assert_eq!(
        std::fs::read(second.root().join("plugins/gamma/b.rs")).unwrap(),
        b"b2"
    );
    assert_eq!(
        second.status().await.development.plugins["gamma"].home.code,
        Some(HomeState::Registered)
    );

    second.stop().await;
    first.stop().await;
}

/// An unfollowed unit whose content could not be fetched shows `HomeState::Behind` with
/// `AttentionKind::HomeBehind`, does not revert a factory-reserved plugin taken over elsewhere,
/// and does not block registering clean drafts in other units.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn unfollowed_units_report_home_behind_and_never_block_or_revert_factory_takeover() {
    let mesh = Mesh::default();
    let provider = ScriptedProvider::new(vec![]);
    let first = space::founded(&mesh, provider.clone()).await;
    loads(&first, FIXTURE_CUSTOM);

    // Take over factory-reserved `fixture` with a source directory on `first`.
    let registered = source_fixture(
        first.root(),
        &first.store,
        &first.development,
        first.kernel.registry(),
        "fixture",
        FIXTURE_CUSTOM,
    )
    .await;
    let Some(CodeChoice::Directory(directory)) = registered.given()[0].code else {
        panic!("expected directory takeover");
    };
    // Remove the source manifest blob from `first` before `second` joins so `second` cannot
    // follow `plugins/fixture` (all nodes answer `NOT_HELD`, failing fast without waiting).
    std::fs::remove_file(first.store.blob_path(&directory.tree)).unwrap();

    let second_home = tempfile::tempdir().unwrap();
    space::join(&mesh, &first, second_home.path(), "second").await;
    let runtime = factory_runtime(fixture(provider.clone(), provider.clone()));
    runtime.insert(FIXTURE_CUSTOM, fixture(provider.clone(), provider));
    let second = space::start_with(&mesh, second_home, runtime).await;

    let status = second.status().await;
    assert!(matches!(
        &status.development.plugins["fixture"].home.code,
        Some(HomeState::Behind {
            failed: Some(FollowFailure::Content {
                cause: ContentFailure::Missing { hash, unreached }
            })
        }) if *hash == directory.tree && unreached.is_empty()
    ));
    let attention = status.attention();
    let behind_item = attention
        .iter()
        .find(|item| matches!(item.kind, AttentionKind::HomeBehind { .. }))
        .unwrap();
    assert_eq!(
        behind_item.next.first,
        [Step::AskOwner(OwnerAction::HostFault)]
    );

    // Registering a clean draft in `AGENTS.md` on `second` succeeds and leaves `fixture`'s
    // registered source directory untouched.
    std::fs::write(second.root().join("AGENTS.md"), "Clean draft.\n").unwrap();
    let applied = apply(&second).await;
    assert!(applied.space.registered().is_some());
    let intent = second
        .kernel
        .registry()
        .registered_intent(None)
        .await
        .unwrap();
    assert_eq!(intent.plugins["fixture"].directory(), Some(&directory));

    second.stop().await;
    first.stop().await;
}

/// Conflicting drafts (both modified elsewhere and deleted elsewhere) block Space registration
/// with full provenance and clear cleanly through `CallStep::Discard` (`self_rewind --overwrite`).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn conflicting_drafts_block_apply_and_discard_clears_modified_and_deleted_conflicts() {
    let provider = ScriptedProvider::new(vec![]);
    let (_mesh, first, second) = space::two_nodes(provider.clone(), provider).await;

    std::fs::write(first.root().join("AGENTS.md"), "Guide v1.\n").unwrap();
    apply(&first).await;
    home_followed(&second, &first).await;

    // Create local drafts on `second` for both `config.toml` and `AGENTS.md`.
    let mut local_doc = configuration();
    local_doc["run"] = serde_json::json!({"max_rounds": 4});
    write_configuration(&second, &local_doc);
    std::fs::write(second.root().join("AGENTS.md"), "Second local draft.\n").unwrap();

    // On `first`, an Agent modifies `config.toml` and deletes `AGENTS.md` with an explicit reason.
    let mut remote_doc = configuration();
    remote_doc["run"] = serde_json::json!({"max_rounds": 9});
    write_configuration(&first, &remote_doc);
    std::fs::remove_file(first.root().join("AGENTS.md")).unwrap();
    let session = first.kernel.open_session("work").await.unwrap();
    let reason: Reason = "switch config and drop guide".parse().unwrap();
    let agent = Initiator::Agent {
        session: SessionRef {
            id: session.id,
            name: session.name,
        },
        call: CallId::new(),
        reason: reason.clone(),
    };
    let remote_id = first
        .development
        .apply(first.kernel.registry(), agent, &CancellationToken::new())
        .await
        .unwrap()
        .registered()
        .unwrap()
        .registration
        .id;
    home_followed(&second, &first).await;

    // Status reports both conflicts with provenance and `CallStep::Discard`.
    let status = second.status().await;
    assert!(matches!(
        &status.development.configuration.home,
        HomeState::Conflicted { changed_by }
            if changed_by.registration == remote_id
                && changed_by.node.as_str() == "first"
                && changed_by.initiator.reason() == Some(&reason)
    ));
    assert!(matches!(
        &status.development.instructions[&InstructionsFile::Owner].home,
        Some(HomeState::Conflicted { changed_by })
            if changed_by.registration == remote_id && changed_by.node.as_str() == "first"
    ));

    // Applying on `second` is refused before building and names the conflicting registration.
    let failed = second
        .development
        .apply(
            second.kernel.registry(),
            Initiator::Owner { reason: None },
            &CancellationToken::new(),
        )
        .await
        .err()
        .unwrap();
    let Failed::Apply {
        cause: ApplyFailure::Conflicted { conflicts, latest },
        ..
    } = &*failed
    else {
        panic!("expected Conflicted error, got: {failed}");
    };
    assert_eq!((*latest, conflicts.len()), (remote_id, 2));
    let rendered = failed.to_string();
    assert!(
        rendered.contains("first") && rendered.contains("switch config and drop guide"),
        "{rendered}"
    );
    let (registration, paths) = failed
        .next()
        .first
        .into_iter()
        .find_map(|step| match step {
            Step::Call(CallStep::Discard {
                registration,
                paths,
            }) => Some((registration, paths)),
            _ => None,
        })
        .unwrap();
    assert_eq!(registration, RegistrationRef::Space(remote_id));

    // Running that exact discard clears both the modified-elsewhere `config.toml` and the
    // deleted-elsewhere `AGENTS.md`, advancing their baselines to `remote_id`.
    let args = RewindArguments {
        registration,
        paths: Some(paths),
        overwrite: true,
    };
    second
        .development
        .rewind(second.kernel.registry(), args, &CancellationToken::new())
        .await
        .unwrap();
    assert!(!second.root().join("AGENTS.md").exists());
    assert!(second.status().await.attention().is_empty());

    // Reapplying the local edit on top of latest now registers cleanly.
    remote_doc["run"] = serde_json::json!({"max_rounds": 11});
    write_configuration(&second, &remote_doc);
    assert!(apply(&second).await.registered().is_some());

    second.stop().await;
    first.stop().await;
}

/// Space rewind sets each rewound unit's baseline to `latest` (not the rewind target), so
/// subsequent home following preserves the rewound draft.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn space_rewind_sets_baseline_to_latest_so_following_preserves_rewound_draft() {
    let provider = ScriptedProvider::new(vec![]);
    let (_mesh, first, second) = space::two_nodes(provider.clone(), provider).await;

    std::fs::write(first.root().join("AGENTS.md"), "Guide v1.\n").unwrap();
    let reg_v1 = apply(&first).await.registered().unwrap().registration.id;
    std::fs::write(first.root().join("AGENTS.md"), "Guide v2.\n").unwrap();
    apply(&first).await;
    home_followed(&second, &first).await;
    assert_eq!(
        std::fs::read_to_string(second.root().join("AGENTS.md")).unwrap(),
        "Guide v2.\n"
    );

    second
        .development
        .rewind(
            second.kernel.registry(),
            RewindArguments {
                registration: reg_v1.into(),
                paths: Some(vec![IntentPath::Instructions(InstructionsFile::Owner)]),
                overwrite: false,
            },
            &CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(second.root().join("AGENTS.md")).unwrap(),
        "Guide v1.\n"
    );

    // An unrelated registration on `first` triggers home following on `second`, which must
    // follow `profiles/default.md` without overwriting the rewound `AGENTS.md`.
    std::fs::create_dir_all(first.root().join("profiles")).unwrap();
    std::fs::write(
        first.root().join("profiles/default.md"),
        "Unrelated profile.\n",
    )
    .unwrap();
    apply(&first).await;
    home_followed(&second, &first).await;

    assert_eq!(
        std::fs::read_to_string(second.root().join("profiles/default.md")).unwrap(),
        "Unrelated profile.\n"
    );
    assert_eq!(
        std::fs::read_to_string(second.root().join("AGENTS.md")).unwrap(),
        "Guide v1.\n"
    );
    assert_eq!(
        second.status().await.development.instructions[&InstructionsFile::Owner].home,
        Some(HomeState::Modified {
            meaning: Meaning::Different
        })
    );

    second.stop().await;
    first.stop().await;
}

/// Without the baseline's manifest blob locally, a rewind with `overwrite: false` still protects
/// an unregistered local file deletion rather than treating the missing baseline as empty.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn rewind_without_baseline_manifest_still_protects_local_file_deletions() {
    let provider = ScriptedProvider::new(vec![]);
    let (_mesh, first, second) = space::two_nodes(provider.clone(), provider).await;
    for node in [&first, &second] {
        loads(node, ALPHA_V1);
        loads(node, ALPHA_V2);
    }

    let dir = first.root().join("plugins/delta");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.rs"), b"a1").unwrap();
    std::fs::write(dir.join("b.rs"), b"b1").unwrap();
    retain_build(first.root(), &first.store, &dir, ALPHA_V1).await;
    let reg_v1 = apply(&first).await.registered().unwrap();
    let Some(CodeChoice::Directory(baseline)) = reg_v1.given()[0].code else {
        panic!("expected directory origin");
    };
    home_followed(&second, &first).await;

    // Delete `b.rs` locally without registering, and drop the baseline manifest blob locally.
    let deleted = second.root().join("plugins/delta/b.rs");
    std::fs::remove_file(&deleted).unwrap();
    std::fs::remove_file(second.store.blob_path(&baseline.tree)).unwrap();

    // Another registration updates `a.rs` while keeping `b.rs`; `second` keeps its old baseline
    // because `plugins/delta` holds a draft.
    std::fs::write(dir.join("a.rs"), b"a2").unwrap();
    retain_build(first.root(), &first.store, &dir, ALPHA_V2).await;
    let reg_v2 = apply(&first).await.registered().unwrap().registration.id;
    home_followed(&second, &first).await;

    let failed = second
        .development
        .rewind(
            second.kernel.registry(),
            RewindArguments {
                registration: reg_v2.into(),
                paths: Some(vec!["plugins/delta".parse().unwrap()]),
                overwrite: false,
            },
            &CancellationToken::new(),
        )
        .await
        .err()
        .unwrap();
    let Failed::Rewind {
        cause: RewindFailure::Blocked { conflicts, .. },
        ..
    } = &*failed
    else {
        panic!("expected the rewind to be blocked, got: {failed}");
    };
    let unregistered: Vec<_> = conflicts
        .iter()
        .flat_map(|conflict| &conflict.conflicts)
        .filter_map(|conflict| match conflict {
            tree::WriteConflict::Unregistered { path } => Some(path.as_path()),
            _ => None,
        })
        .collect();
    assert!(
        unregistered.contains(&deleted.as_path()),
        "deleted file must be protected as unregistered: {conflicts:?}"
    );
    assert!(!deleted.exists());

    second.stop().await;
    first.stop().await;
}

/// Make this node fail to record what a unit of the home last followed.
#[expect(clippy::unwrap_used, reason = "behavior fixtures fail with context")]
fn refuse_baselines(root: &Path) {
    let sql = rusqlite::Connection::open(root.join("enco.db")).unwrap();
    sql.execute_batch("CREATE TRIGGER refuse_baseline BEFORE INSERT ON home_baselines BEGIN SELECT RAISE(FAIL, 'baseline unavailable'); END").unwrap();
}

/// What fails after a file was written may be anything, and the rewind names the file all the same.
#[tokio::test]
async fn a_rewind_that_fails_after_writing_names_what_it_wrote() {
    let root = tempfile::tempdir().unwrap();
    let provider = ScriptedProvider::new(vec![]);
    let runtime = factory_runtime(fixture(provider.clone(), provider));
    let mut document = configuration();
    let (development, registry, _store) =
        scripted_home(root.path(), runtime, document.clone(), vec![]).await;
    let first = registry.registered_intent(None).await.unwrap();
    let path = root.path().join("config.toml");
    let original = std::fs::read(&path).unwrap();
    document["run"] = serde_json::json!({ "max_rounds": 7 });
    std::fs::write(&path, toml::to_string(&document).unwrap()).unwrap();
    let cancel = CancellationToken::new();
    let owner = Initiator::Owner { reason: None };
    development.apply(&registry, owner, &cancel).await.unwrap();

    refuse_baselines(root.path());
    let arguments = RewindArguments {
        registration: first.accepted().unwrap().id.into(),
        paths: None,
        overwrite: false,
    };
    let failed = development.rewind(&registry, arguments, &cancel).await;
    assert_eq!(std::fs::read(&path).unwrap(), original);
    assert!(matches!(
        &*failed.err().unwrap(),
        Failed::Rewind {
            written,
            cause: RewindFailure::Common(CommonError::Host(HostFault::Store(_))),
            ..
        } if *written == [path]
    ));
}

/// Everything the home holds is registered, so a start that fails does not have it registered.
#[tokio::test]
async fn a_start_that_fails_does_not_suggest_to_register() {
    let root = tempfile::tempdir().unwrap();
    let provider = ScriptedProvider::new(vec![]);
    let runtime = factory_runtime(fixture(provider.clone(), provider));
    let (_, registry, store) =
        scripted_home(root.path(), runtime.clone(), configuration(), vec![]).await;
    drop(registry);
    // The home has yet to follow, which the start cannot record.
    let sql = rusqlite::Connection::open(root.path().join("enco.db")).unwrap();
    sql.execute("DELETE FROM home_baselines", []).unwrap();
    refuse_baselines(root.path());
    let deps = registry_deps(store.clone(), runtime, FACTORY_BYTES);
    let failed = try_open_home(root.path(), store, deps, configuration()).await;
    let failed = failed.err().unwrap();
    assert!(matches!(
        &*failed,
        Failed::Start(CommonError::Host(HostFault::Store(_)))
    ));
    let next = failed.next();
    assert!(!next.first.contains(&CallStep::Register.into()));
}
