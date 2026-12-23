#![expect(clippy::unwrap_used, reason = "behavior fixtures fail with context")]
use crate::support;

use enco_core::*;
use enco_host::{
    SqliteStore,
    development::*,
    status::{CallStep, FixTarget, OwnerAction, Step},
};
use enco_kernel::*;
use std::{path::Path, sync::Arc};
use support::*;
use tokio_util::sync::CancellationToken;

async fn home(root: &Path) -> (Arc<Development>, Arc<Registry>, Arc<SqliteStore>) {
    let provider = ScriptedProvider::new(vec![]);
    let runtime = factory_runtime(fixture(provider.clone(), provider.clone()));
    for bytes in [b"one".as_slice(), b"two", b"fixed"] {
        runtime.insert(bytes, fixture(provider.clone(), provider.clone()));
    }
    scripted_home(root, runtime, configuration(), vec![]).await
}

async fn apply_config(
    root: &Path,
    development: &Development,
    registry: &Registry,
    count: u32,
) -> Registered {
    let mut document = configuration();
    document["run"] = serde_json::json!({"max_rounds": count});
    std::fs::write(
        root.join("config.toml"),
        format!(
            "# Keep owner comments\n{}",
            toml::to_string(&document).unwrap()
        ),
    )
    .unwrap();
    development
        .apply(
            registry,
            Initiator::Owner { reason: None },
            &CancellationToken::new(),
        )
        .await
        .unwrap()
        .registered
        .unwrap()
}

async fn rewind(
    development: &Development,
    registry: &Registry,
    registration: RegistrationId,
    paths: Option<Vec<IntentPath>>,
    overwrite: bool,
) -> Result<Rewound, Failed> {
    development
        .rewind(
            registry,
            RewindArguments {
                registration: registration.into(),
                paths,
                overwrite,
            },
            &CancellationToken::new(),
        )
        .await
}

/// Registering the edits makes the same rewind pass; overwriting covers every selected path.
fn assert_refused_unregistered(
    failed: &Failed,
    baseline: RegistrationId,
    paths: Option<Vec<IntentPath>>,
    selected: Vec<IntentPath>,
    file: &Path,
) {
    assert!(
        matches!(&*failed.error, DevelopmentError::RewindRefused { conflicts, .. }
        if matches!(conflicts.as_slice(), [RewindConflict { path, conflicts }]
            if *path == "plugins/alpha".parse().unwrap()
                && matches!(conflicts.as_slice(), [tree::WriteConflict::Unregistered { path }]
                    if path == file)))
    );
    let next = failed.next();
    assert_eq!(
        next.first,
        [
            Step::Call(CallStep::Register),
            Step::Call(CallStep::Rewind(RewindArguments {
                registration: baseline.into(),
                paths,
                overwrite: false,
            })),
        ]
    );
    assert_eq!(
        next.alternative,
        Some(vec![Step::Call(CallStep::Overwrite {
            registration: baseline.into(),
            paths: selected,
        })])
    );
}

#[tokio::test]
async fn rewind_checks_only_files_it_will_overwrite_and_preserves_unselected_units() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path();
    let read = |relative: &str| std::fs::read(root.join(relative)).unwrap();
    let mtime = |relative: &str| {
        std::fs::metadata(root.join(relative))
            .unwrap()
            .modified()
            .unwrap()
    };
    let (development, registry, store) = home(root).await;
    let directory = root.join("plugins/alpha");
    std::fs::create_dir_all(directory.join(".cargo")).unwrap();
    std::fs::write(directory.join(".gitignore"), "/target/\n").unwrap();
    std::fs::write(directory.join(".cargo/config.toml"), "# first\n").unwrap();
    let first = source_fixture(root, &store, &development, &registry, "alpha", b"one").await;
    source_fixture(root, &store, &development, &registry, "unchanged", b"one").await;
    let baseline = apply_config(root, &development, &registry, 20)
        .await
        .registration
        .id;
    let config = read("config.toml");
    std::fs::write(directory.join(".cargo/config.toml"), "# second\n").unwrap();
    source_fixture(root, &store, &development, &registry, "alpha", b"two").await;
    apply_config(root, &development, &registry, 21).await;
    let changed = read("config.toml");
    let edited = directory.join("source.txt");
    std::fs::write(&edited, b"owner edit").unwrap();
    std::fs::write(
        root.join("plugins/unchanged/source.txt"),
        b"leave this edit",
    )
    .unwrap();
    std::fs::create_dir_all(root.join("plugins/draft")).unwrap();
    std::fs::write(root.join("plugins/draft/new.txt"), b"unregistered").unwrap();
    let alpha_path: IntentPath = "plugins/alpha".parse().unwrap();
    let failed = rewind(&development, &registry, baseline, None, false)
        .await
        .err()
        .unwrap();
    assert_refused_unregistered(
        &failed,
        baseline,
        None,
        vec![IntentPath::Configuration, alpha_path.clone()],
        &edited,
    );
    assert_eq!(read("config.toml"), changed);
    // Naming a path without `overwrite: true` still refuses to overwrite unregistered edits.
    let alpha = vec![alpha_path.clone()];
    let named = rewind(
        &development,
        &registry,
        baseline,
        Some(alpha.clone()),
        false,
    )
    .await
    .err()
    .unwrap();
    assert_refused_unregistered(
        &named,
        baseline,
        Some(alpha.clone()),
        alpha.clone(),
        &edited,
    );
    assert_eq!(read("plugins/alpha/source.txt"), b"owner edit");
    rewind(&development, &registry, baseline, Some(alpha), true)
        .await
        .unwrap();
    assert_eq!(read("plugins/alpha/.cargo/config.toml"), b"# first\n");
    let modified = mtime("plugins/alpha/.cargo/config.toml");
    // Retrying the default selection neither conflicts with nor rewrites files already restored.
    let result = rewind(&development, &registry, baseline, None, false)
        .await
        .unwrap();
    assert_eq!(result.written, [IntentPath::Configuration]);
    assert_eq!(result.unchanged, [alpha_path]);
    assert_eq!(read("config.toml"), config);
    assert_eq!(read("plugins/alpha/source.txt"), b"one");
    assert_eq!(mtime("plugins/alpha/.cargo/config.toml"), modified);
    assert_eq!(read("plugins/unchanged/source.txt"), b"leave this edit");
    assert_eq!(read("plugins/draft/new.txt"), b"unregistered");
    let status = registry.status().await.unwrap();
    let alpha = status
        .plugins
        .iter()
        .find(|plugin| plugin.id == first.given()[0].id.plugin)
        .unwrap();
    assert_ne!(
        running_activation(alpha).unwrap().artifact,
        first.given()[0].artifact().unwrap()
    );
}

#[tokio::test]
async fn rewind_follows_identity_through_rename() {
    let root = tempfile::tempdir().unwrap();
    let (development, registry, store) = home(root.path()).await;
    let first = source_fixture(
        root.path(),
        &store,
        &development,
        &registry,
        "alpha",
        b"one",
    )
    .await;
    let cancel = CancellationToken::new();
    development
        .rename(
            &registry,
            &"alpha".parse().unwrap(),
            &"beta".parse().unwrap(),
            Initiator::Owner { reason: None },
            &cancel,
        )
        .await
        .unwrap();
    let renamed = rewind(&development, &registry, first.registration.id, None, false)
        .await
        .unwrap();
    assert!(renamed.written.is_empty() && renamed.unchanged.is_empty());
    source_fixture(root.path(), &store, &development, &registry, "beta", b"two").await;
    let preview = development
        .history(
            &registry,
            HistoryQuery::Compare {
                from: Some(HistoryPoint::Home),
                to: HistoryPoint::Registration(first.registration.id.into()),
            },
            &cancel,
        )
        .await
        .unwrap()
        .comparison
        .unwrap();
    assert_eq!(preview.units[0].path, "plugins/beta".parse().unwrap());
    assert!(
        matches!(preview.next().unwrap().first.as_slice(), [Step::Call(CallStep::Rewind(args))] if args.paths.as_ref().unwrap() == &["plugins/beta".parse().unwrap()] && !args.overwrite)
    );
    let result = rewind(&development, &registry, first.registration.id, None, false)
        .await
        .unwrap();
    assert_eq!(result.written, ["plugins/beta".parse().unwrap()]);
    assert!(!root.path().join("plugins/alpha").exists());
    assert_eq!(
        std::fs::read(root.path().join("plugins/beta/source.txt")).unwrap(),
        b"one"
    );
    // Either of its names addresses the one directory it now has.
    let names = ["plugins/alpha", "plugins/beta"].map(|path| path.parse().unwrap());
    let paths = Some(names.into());
    let again = rewind(&development, &registry, first.registration.id, paths, false)
        .await
        .unwrap();
    assert_eq!(again.unchanged, ["plugins/beta".parse().unwrap()]);
    assert_eq!(
        registry.registered_intent(None).await.unwrap().plugins["beta"].id,
        first.given()[0].id.plugin
    );
    source_fixture(root.path(), &store, &development, &registry, "beta", b"one").await;
    let directory = root.path().join("plugins/beta");
    std::fs::write(
        directory.join("source.txt"),
        b"unregistered after restoring",
    )
    .unwrap();
    let reverted = rewind(&development, &registry, first.registration.id, None, false)
        .await
        .unwrap();
    assert!(reverted.written.is_empty() && reverted.unchanged.is_empty());
    assert_eq!(
        std::fs::read(directory.join("source.txt")).unwrap(),
        b"unregistered after restoring"
    );
}

/// A directory holds the files of the plugin its name addresses, so a removed plugin is written
/// back only once no other plugin has its name.
#[tokio::test]
async fn a_rewind_never_writes_a_removed_plugin_over_the_one_that_has_its_name_now() {
    let root = tempfile::tempdir().unwrap();
    let (development, registry, store) = home(root.path()).await;
    let cancel = CancellationToken::new();
    let owner = || Initiator::Owner { reason: None };
    let register = async |name, bytes| {
        source_fixture(root.path(), &store, &development, &registry, name, bytes).await
    };
    let rename = async |name: &str, to: &str| {
        let (name, to) = (name.parse().unwrap(), to.parse().unwrap());
        let renamed = development.rename(&registry, &name, &to, owner(), &cancel);
        renamed.await.unwrap();
    };
    let source = |name: &str| {
        let file = root.path().join("plugins").join(name).join("source.txt");
        std::fs::read(file).unwrap()
    };
    let removed = register("alpha", b"one").await.given()[0].id.plugin;
    let both = register("beta", b"two").await.registration.id;
    std::fs::remove_dir_all(root.path().join("plugins/alpha")).unwrap();
    development
        .apply(&registry, owner(), &cancel)
        .await
        .unwrap();
    let alpha: IntentPath = "plugins/alpha".parse().unwrap();
    let preview = async || {
        let query = HistoryQuery::Compare {
            from: Some(HistoryPoint::Home),
            to: HistoryPoint::Registration(both.into()),
        };
        let shown = development.history(&registry, query, &cancel).await;
        shown.unwrap().comparison.unwrap()
    };
    let units = |preview: &Comparison, name_taken: bool| -> Vec<_> {
        let units = preview.units.iter();
        let units = units.filter(|unit| unit.name_taken == name_taken);
        units.map(|unit| (unit.plugin, unit.path.clone())).collect()
    };
    // While the name is free, its directory is the removed plugin's, also with a draft in it.
    let directory = root.path().join("plugins/alpha");
    std::fs::create_dir(&directory).unwrap();
    std::fs::write(directory.join("source.txt"), b"draft").unwrap();
    assert_eq!(
        units(&preview().await, false),
        [(Some(removed), alpha.clone())]
    );
    std::fs::remove_dir_all(&directory).unwrap();

    rename("beta", "alpha").await;
    let refused = async |held: &[u8]| {
        let preview = preview().await;
        assert_eq!(units(&preview, true), [(Some(removed), alpha.clone())]);
        assert!(preview.next().is_none());
        let rewound = rewind(&development, &registry, both, None, true).await;
        assert!(matches!(
            &*rewound.err().unwrap().error,
            DevelopmentError::RewindNameTaken { path } if *path == alpha
        ));
        assert_eq!(source("alpha"), held);
    };
    // Whether or not the plugin there now has other files than it had, and also while the
    // removed one's cannot be read.
    refused(b"two").await;
    register("alpha", b"fixed").await;
    refused(b"fixed").await;
    let intent = registry.registered_intent(Some(both)).await.unwrap();
    let manifest = store.blob_path(&intent.tree_of(removed).unwrap());
    let kept = std::fs::read(&manifest).unwrap();
    std::fs::remove_file(&manifest).unwrap();
    refused(b"fixed").await;
    std::fs::write(&manifest, kept).unwrap();

    rename("alpha", "gamma").await;
    let rewound = rewind(&development, &registry, both, None, false).await;
    assert_eq!(
        rewound.unwrap().written,
        [alpha.clone(), "plugins/gamma".parse().unwrap()]
    );
    assert_eq!(source("alpha"), b"one");
    assert_eq!(source("gamma"), b"two");
}

#[tokio::test]
async fn rewind_refuses_to_remove_ignored_content() {
    let root = tempfile::tempdir().unwrap();
    let (development, registry, store) = home(root.path()).await;
    let initial = registry
        .registered_intent(None)
        .await
        .unwrap()
        .registration()
        .unwrap();
    source_fixture(root.path(), &store, &development, &registry, "beta", b"one").await;
    let directory = root.path().join("plugins/beta");
    std::fs::create_dir(directory.join(".git")).unwrap();
    std::fs::write(directory.join(".git/owner"), b"keep").unwrap();
    let paths = Some(vec!["plugins/beta".parse().unwrap()]);
    for overwrite in [false, true] {
        let failed = rewind(&development, &registry, initial, paths.clone(), overwrite)
            .await
            .err()
            .unwrap();
        assert!(
            matches!(&*failed.error, DevelopmentError::RewindRefused { conflicts, .. }
            if conflicts.iter().any(|unit| unit.conflicts.iter().any(|conflict|
                matches!(conflict, tree::WriteConflict::Ignored { path } if *path == directory.join(".git")))))
        );
    }
    assert!(directory.join("source.txt").exists());
    std::fs::remove_dir_all(directory.join(".git")).unwrap();
    let result = rewind(&development, &registry, initial, paths, false)
        .await
        .unwrap();
    assert_eq!(result.removed, ["plugins/beta".parse().unwrap()]);
    assert!(!directory.exists());
}

#[tokio::test]
async fn history_reports_missing_content_locally_and_rewind_preflights_before_writing() {
    let root = tempfile::tempdir().unwrap();
    let (development, registry, store) = home(root.path()).await;
    let first = source_fixture(
        root.path(),
        &store,
        &development,
        &registry,
        "alpha",
        b"one",
    )
    .await;
    source_fixture(
        root.path(),
        &store,
        &development,
        &registry,
        "alpha",
        b"two",
    )
    .await;
    apply_config(root.path(), &development, &registry, 22).await;
    let config = std::fs::read(root.path().join("config.toml")).unwrap();
    std::fs::remove_file(store.blob_path(&ContentHash::of(b"one"))).unwrap();
    let history = development
        .history(
            &registry,
            HistoryQuery::Compare {
                from: Some(HistoryPoint::Registration(first.registration.id.into())),
                to: HistoryPoint::Home,
            },
            &CancellationToken::new(),
        )
        .await
        .unwrap();
    let units = history.comparison.unwrap().units;
    assert!(
        units
            .iter()
            .any(|unit| unit.path == "config.toml".parse().unwrap() && unit.files.iter().any(|file| matches!(&file.change, FileDifference::Text { diff } if diff.contains("max_rounds"))))
    );
    let missing = units
        .iter()
        .find(|unit| unit.path == "plugins/alpha".parse().unwrap())
        .unwrap()
        .unavailable
        .as_ref()
        .unwrap();
    assert_eq!(
        missing.point,
        HistoryPoint::Registration(first.registration.id.into())
    );
    assert!(
        matches!(missing.cause, ContentFailure::Missing { hash, .. } if hash == ContentHash::of(b"one"))
    );
    let failed = rewind(&development, &registry, first.registration.id, None, false)
        .await
        .err()
        .unwrap();
    assert!(
        matches!(&*failed.error, DevelopmentError::RewindContent { path, unavailable }
        if *path == "plugins/alpha".parse().unwrap()
            && unavailable.point == HistoryPoint::Registration(first.registration.id.into())
            && matches!(unavailable.cause, ContentFailure::Missing { hash, .. } if hash == ContentHash::of(b"one")))
    );
    assert_eq!(
        std::fs::read(root.path().join("config.toml")).unwrap(),
        config
    );
    assert_eq!(
        std::fs::read(root.path().join("plugins/alpha/source.txt")).unwrap(),
        b"two"
    );
}

#[tokio::test]
async fn unchanged_units_with_removed_blobs_are_skipped_by_comparison_and_rewind() {
    let root = tempfile::tempdir().unwrap();
    let (development, registry, store) = home(root.path()).await;
    let plugin = source_fixture(
        root.path(),
        &store,
        &development,
        &registry,
        "alpha",
        b"one",
    )
    .await;
    let configured = apply_config(root.path(), &development, &registry, 22).await;
    let manifest = match plugin.given()[0].code {
        Some(CodeChoice::Directory(directory)) => directory.tree,
        ref other => panic!("expected directory origin: {other:?}"),
    };
    std::fs::remove_file(store.blob_path(&manifest)).unwrap();
    std::fs::remove_file(store.blob_path(&ContentHash::of(b"one"))).unwrap();

    let between = development
        .history(
            &registry,
            HistoryQuery::Compare {
                from: Some(HistoryPoint::Registration(plugin.registration.id.into())),
                to: HistoryPoint::Registration(configured.registration.id.into()),
            },
            &CancellationToken::new(),
        )
        .await
        .unwrap()
        .comparison
        .unwrap();
    assert_eq!(between.units.len(), 1);
    assert_eq!(between.units[0].path, "config.toml".parse().unwrap());
    assert!(between.units[0].unavailable.is_none());

    let against_home = development
        .history(
            &registry,
            HistoryQuery::Compare {
                from: None,
                to: HistoryPoint::Home,
            },
            &CancellationToken::new(),
        )
        .await
        .unwrap()
        .comparison
        .unwrap();
    assert!(against_home.units.is_empty());

    let rewound = rewind(
        &development,
        &registry,
        plugin.registration.id,
        Some(vec!["plugins/alpha".parse().unwrap()]),
        false,
    )
    .await
    .unwrap();
    assert_eq!(rewound.unchanged, ["plugins/alpha".parse().unwrap()]);
}

#[tokio::test]
async fn a_generation_replaced_during_its_trial_stays_unpromoted_and_inactive() {
    let root = tempfile::tempdir().unwrap();
    let (development, registry, store) = home(root.path()).await;
    let selected = |changes: &[UnitChange]| match changes {
        [
            ..,
            UnitChange::Plugin {
                change: PluginChangeKind::Created { here, .. } | PluginChangeKind::Code { here, .. },
                ..
            },
        ] => (here.health.clone(), here.active),
        _ => panic!("the registration chose no code"),
    };
    let first = source_fixture(
        root.path(),
        &store,
        &development,
        &registry,
        "alpha",
        b"one",
    )
    .await;
    assert_eq!(selected(&first.changes), (Some(Health::Trial), true));
    source_fixture(
        root.path(),
        &store,
        &development,
        &registry,
        "alpha",
        b"two",
    )
    .await;
    let earlier = registry
        .registration(&first.registration.id.into())
        .await
        .unwrap();
    assert_eq!(selected(&earlier.changes), (Some(Health::Trial), false));
}

/// Make this node fail to write that it follows a registration, until the guard is dropped.
struct FollowRefused(rusqlite::Connection);

impl FollowRefused {
    fn at(root: &Path) -> Self {
        let sql = rusqlite::Connection::open(root.join("enco.db")).unwrap();
        sql.execute_batch("CREATE TRIGGER refuse_follow BEFORE INSERT ON followed BEGIN SELECT RAISE(FAIL, 'follow unavailable'); END").unwrap();
        Self(sql)
    }
}

impl Drop for FollowRefused {
    fn drop(&mut self) {
        self.0.execute_batch("DROP TRIGGER refuse_follow").unwrap();
    }
}

#[tokio::test]
async fn an_apply_first_follows_a_registration_the_node_had_not_followed() {
    let root = tempfile::tempdir().unwrap();
    let (development, registry, store) = home(root.path()).await;
    let refused = FollowRefused::at(root.path());
    let accepted = apply_config(root.path(), &development, &registry, 1).await;
    assert!(accepted.unfollowed.is_some());
    assert_ne!(
        registry.view().config.registration,
        accepted.registration.id
    );
    drop(refused);
    // The home is what was just registered: nothing is offered, and the node catches up.
    let again = development
        .apply(
            &registry,
            Initiator::Owner { reason: None },
            &CancellationToken::new(),
        )
        .await
        .unwrap();
    assert!(again.registered.is_none());
    assert_eq!(
        registry.view().config.registration,
        accepted.registration.id
    );
    assert!(store.unfollowed().await.unwrap().is_empty());
}

#[tokio::test]
async fn a_rename_first_follows_a_registration_the_node_had_not_followed() {
    let root = tempfile::tempdir().unwrap();
    let (development, registry, store) = home(root.path()).await;
    source_fixture(
        root.path(),
        &store,
        &development,
        &registry,
        "extra",
        b"one",
    )
    .await;
    let refused = FollowRefused::at(root.path());
    let accepted = apply_config(root.path(), &development, &registry, 1).await;
    assert!(accepted.unfollowed.is_some());
    drop(refused);
    // The rename is prepared on the registration the node had not followed, so it is
    // registered at once and the directory moves only for a rename that stands.
    let renamed = development
        .rename(
            &registry,
            &"extra".parse().unwrap(),
            &"other".parse().unwrap(),
            Initiator::Owner { reason: None },
            &CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(renamed.registration.id.0, accepted.registration.id.0 + 1);
    assert!(root.path().join("plugins/other").is_dir());
    assert!(!root.path().join("plugins/extra").exists());
}

/// A rename whose decision is not known may be registered: the next steps leave the moved
/// directory where it is and repeat nothing.
#[tokio::test]
async fn a_rename_whose_decision_is_unknown_is_not_repeated_and_moves_nothing_back() {
    let root = tempfile::tempdir().unwrap();
    let (development, registry, store) = home(root.path()).await;
    source_fixture(
        root.path(),
        &store,
        &development,
        &registry,
        "extra",
        b"one",
    )
    .await;
    let sql = rusqlite::Connection::open(root.path().join("enco.db")).unwrap();
    sql.execute_batch("CREATE TRIGGER reject_registration BEFORE INSERT ON registrations BEGIN SELECT RAISE(FAIL, 'registration unavailable'); END").unwrap();
    let rename = |to: &'static str| {
        let (development, registry) = (development.clone(), registry.clone());
        async move {
            development
                .rename(
                    &registry,
                    &"extra".parse().unwrap(),
                    &to.parse().unwrap(),
                    Initiator::Owner { reason: None },
                    &CancellationToken::new(),
                )
                .await
        }
    };
    let unknown = rename("other").await.err().unwrap();
    assert!(unknown.decision_unknown());
    assert_eq!(unknown.next().first, [Step::Call(CallStep::Recheck)]);
    // The control plane has stopped. What it now refuses is not registered: the directory
    // goes back, and the rename is repeated once the owner has restarted Enco.
    std::fs::rename(
        root.path().join("plugins/other"),
        root.path().join("plugins/extra"),
    )
    .unwrap();
    let refused = rename("another").await.err().unwrap();
    assert!(!refused.decision_unknown());
    assert!(matches!(
        refused.next().first.as_slice(),
        [
            Step::Fix(FixTarget::MoveDirectory { .. }),
            Step::AskOwner(OwnerAction::Restart),
            Step::Call(CallStep::Rename { .. })
        ]
    ));
}

#[tokio::test]
async fn history_pages_provenance_and_status_bounds_are_independent_of_history_length() {
    let root = tempfile::tempdir().unwrap();
    let (development, registry, store) = home(root.path()).await;
    for count in 1..=HISTORY_PAGE_SIZE + 1 {
        apply_config(
            root.path(),
            &development,
            &registry,
            u32::try_from(count).unwrap(),
        )
        .await;
    }
    let reason = "Use the owner timezone";
    let main = root_named(&store, "main").await;
    let actor = Initiator::Agent {
        session: SessionRef {
            id: main.id,
            name: main.name,
        },
        call: CallId::new(),
        reason: reason.parse().unwrap(),
    };
    let mut document = configuration();
    document["owner"]["timezone"] = "Europe/Paris".into();
    std::fs::write(
        root.path().join("config.toml"),
        toml::to_string(&document).unwrap(),
    )
    .unwrap();
    let applied = development
        .apply(&registry, actor.clone(), &CancellationToken::new())
        .await
        .unwrap()
        .registered
        .unwrap();
    let cancel = CancellationToken::new();
    let page = development
        .history(&registry, HistoryQuery::List { before: None }, &cancel)
        .await
        .unwrap();
    assert_eq!(page.registrations.len(), HISTORY_PAGE_SIZE);
    assert_eq!(page.registrations[0].id, applied.registration.id.into());
    assert_eq!(page.registrations[0].initiator, actor);
    assert_eq!(page.registrations[0].node, store.member().name);
    assert_eq!(
        page.registrations[0].initiator.reason().map(Reason::as_str),
        Some(reason)
    );
    assert!(page.registrations[0].changes.iter().any(|change| matches!(change, UnitChange::File { change: FileChangeKind::Configuration { sections }, .. } if sections == &["owner", "run"])));
    let older = development
        .history(
            &registry,
            HistoryQuery::List {
                before: page.before,
            },
            &cancel,
        )
        .await
        .unwrap();
    assert_eq!(older.registrations.len(), 3);
    assert!(older.before.is_none());
    let detail = development
        .history(
            &registry,
            HistoryQuery::Compare {
                from: None,
                to: HistoryPoint::Registration(applied.registration.id.into()),
            },
            &cancel,
        )
        .await
        .unwrap();
    assert_eq!(detail.registrations.len(), 1);
    assert!(
        detail.comparison.unwrap().units[0].files.iter().any(|file| matches!(&file.change, FileDifference::Text { diff } if diff.contains("Europe/Paris")))
    );
    let (status, _) = development.status(&registry).await.unwrap();
    assert_eq!(status.recent_registrations.len(), RECENT_REGISTRATIONS);
    assert!(matches!(status.configuration.home, HomeState::Registered));
    assert_eq!(
        status.configuration.registry.running,
        applied.registration.id
    );
}

#[tokio::test]
async fn large_history_results_keep_a_unit_summary_and_save_the_full_diff() {
    let root = tempfile::tempdir().unwrap();
    let provider = ScriptedProvider::new(vec![
        calls(vec![call("self_history", r#"{"to":"home"}"#)]),
        reply("reviewed"),
    ]);
    let runtime = factory_runtime(fixture(provider.clone(), provider));
    let (development, registry, store) =
        scripted_home(root.path(), runtime, configuration(), vec![]).await;
    std::fs::create_dir_all(root.path().join("plugins/draft")).unwrap();
    let lines: String = (0..10_000)
        .map(|index| format!("line-{index}: draft content for review\n"))
        .collect();
    std::fs::write(root.path().join("plugins/draft/source.txt"), lines).unwrap();
    std::fs::write(root.path().join("plugins/draft/empty"), b"").unwrap();
    let kernel = Kernel::start(
        kernel_deps(
            root.path(),
            store.clone(),
            registry,
            None,
            Some(development),
        )
        .await,
    )
    .await
    .unwrap();
    let session = kernel.open_session("review").await.unwrap();
    let mut rx = kernel.subscribe(session.id).await.unwrap();
    kernel
        .submit(
            session.id,
            EventId::new(),
            "review pending intent".into(),
            Vec::new(),
        )
        .await
        .unwrap();
    let log = finish(&mut rx).await;
    let (preview, full) = log
        .iter()
        .find_map(|entry| match &entry.body {
            EntryBody::ToolCallSettled {
                outcome: Settlement::Ok,
                content,
                full,
                ..
            } => Some((content, full.unwrap())),
            _ => None,
        })
        .unwrap();
    assert!(preview.contains("plugins/draft"));
    let full = String::from_utf8(store.get_blob(&full).await.unwrap()).unwrap();
    assert!(full.contains("line-9999") && full.contains("plugins/draft/empty"));
    assert!(preview.len() < full.len());
    kernel.shutdown().await.unwrap();
}

#[tokio::test]
async fn rewind_refuses_ignore_rule_changes_before_writing_any_selected_path() {
    let root = tempfile::tempdir().unwrap();
    let (development, registry, store) = home(root.path()).await;
    let directory = root.path().join("plugins/alpha");
    std::fs::create_dir(&directory).unwrap();
    std::fs::write(directory.join(".gitignore"), "/target/\n").unwrap();
    let first = source_fixture(
        root.path(),
        &store,
        &development,
        &registry,
        "alpha",
        b"one",
    )
    .await;
    std::fs::write(directory.join(".gitignore"), "/target/\nprivate\n").unwrap();
    source_fixture(
        root.path(),
        &store,
        &development,
        &registry,
        "alpha",
        b"two",
    )
    .await;
    std::fs::write(directory.join("private"), b"owner bytes").unwrap();
    let failed = rewind(&development, &registry, first.registration.id, None, false)
        .await
        .err()
        .unwrap();
    assert!(matches!(
        *failed.error,
        DevelopmentError::RewindRefused { .. }
    ));
    assert_eq!(
        std::fs::read(directory.join("private")).unwrap(),
        b"owner bytes"
    );
    assert_eq!(std::fs::read(directory.join("source.txt")).unwrap(), b"two");
    assert_eq!(
        std::fs::read(directory.join(".gitignore")).unwrap(),
        b"/target/\nprivate\n"
    );
}

#[tokio::test]
async fn configuration_rewind_preserves_an_existing_file_link() {
    let root = tempfile::tempdir().unwrap();
    let (development, registry, _) = home(root.path()).await;
    let initial = registry
        .registered_intent(None)
        .await
        .unwrap()
        .registration()
        .unwrap();
    let original = std::fs::read(root.path().join("config.toml")).unwrap();
    apply_config(root.path(), &development, &registry, 30).await;
    std::fs::rename(
        root.path().join("config.toml"),
        root.path().join("owner.toml"),
    )
    .unwrap();
    std::os::unix::fs::symlink("owner.toml", root.path().join("config.toml")).unwrap();
    let cancel = CancellationToken::new();
    assert!(
        development
            .apply(&registry, Initiator::Owner { reason: None }, &cancel)
            .await
            .unwrap()
            .registered
            .is_none()
    );
    rewind(&development, &registry, initial, None, false)
        .await
        .unwrap();
    assert_eq!(
        std::fs::read_link(root.path().join("config.toml")).unwrap(),
        Path::new("owner.toml")
    );
    assert_eq!(
        std::fs::read(root.path().join("owner.toml")).unwrap(),
        original
    );
}

#[tokio::test]
async fn status_history_and_apply_agree_on_text_only_added_and_removed_drafts() {
    let root = tempfile::tempdir().unwrap();
    let (development, registry, store) = home(root.path()).await;
    let cancel = CancellationToken::new();
    let compare_home = || async {
        development
            .history(
                &registry,
                HistoryQuery::Compare {
                    from: None,
                    to: HistoryPoint::Home,
                },
                &cancel,
            )
            .await
            .unwrap()
            .comparison
            .unwrap()
    };

    source_fixture(
        root.path(),
        &store,
        &development,
        &registry,
        "alpha",
        b"one",
    )
    .await;
    // Comment-only changes in both config.toml and a rebuilt plugin directory.
    let mut config = std::fs::read_to_string(root.path().join("config.toml")).unwrap();
    config.push_str("\n# owner note\n");
    std::fs::write(root.path().join("config.toml"), &config).unwrap();
    let alpha = root.path().join("plugins/alpha");
    std::fs::write(alpha.join("source.txt"), b"one // comment").unwrap();
    retain_build(root.path(), &store, &alpha, b"one").await;

    let (status, _) = development.status(&registry).await.unwrap();
    assert_eq!(
        status.configuration.home,
        HomeState::Modified {
            meaning: Meaning::Same
        }
    );
    assert_eq!(
        status.plugins["alpha"].home.code,
        Some(HomeState::Modified {
            meaning: Meaning::Same
        })
    );
    let diff = compare_home().await;
    assert_eq!(diff.units.len(), 2);
    assert!(diff.next().is_none());
    let applied = development
        .apply(&registry, Initiator::Owner { reason: None }, &cancel)
        .await
        .unwrap();
    assert!(applied.registered.is_none());
    assert_eq!(
        applied.text_only,
        [IntentPath::Configuration, "plugins/alpha".parse().unwrap()]
    );

    // Added draft: status, history and apply all see a registrable change.
    let instructions = root.path().join("AGENTS.md");
    std::fs::write(&instructions, "Be brief.\n").unwrap();
    let (status, _) = development.status(&registry).await.unwrap();
    assert_eq!(
        status.instructions[&InstructionsFile::Owner].home,
        Some(HomeState::Added)
    );
    let diff = compare_home().await;
    assert_eq!(diff.next().unwrap().first, [Step::Call(CallStep::Register)]);
    assert!(
        development
            .apply(&registry, Initiator::Owner { reason: None }, &cancel)
            .await
            .unwrap()
            .registered
            .is_some()
    );

    // Removed draft: status, history and apply all see a registrable removal.
    std::fs::remove_file(&instructions).unwrap();
    let (status, _) = development.status(&registry).await.unwrap();
    assert_eq!(
        status.instructions[&InstructionsFile::Owner].home,
        Some(HomeState::Removed)
    );
    let diff = compare_home().await;
    assert_eq!(diff.next().unwrap().first, [Step::Call(CallStep::Register)]);
    assert!(
        development
            .apply(&registry, Initiator::Owner { reason: None }, &cancel)
            .await
            .unwrap()
            .registered
            .is_some()
    );
}

#[tokio::test]
async fn history_diffs_unusable_text_and_reports_unlisted_directories_without_failing() {
    let root = tempfile::tempdir().unwrap();
    let (development, registry, _) = home(root.path()).await;
    let cancel = CancellationToken::new();
    let compare_home = || async {
        development
            .history(
                &registry,
                HistoryQuery::Compare {
                    from: None,
                    to: HistoryPoint::Home,
                },
                &cancel,
            )
            .await
            .unwrap()
    };

    // An instructions file longer than registration accepts still shows its text diff, while
    // register is not suggested.
    let owner = root.path().join("AGENTS.md");
    std::fs::write(&owner, "a".repeat(Instructions::MAX_BYTES + 1)).unwrap();
    let answer = compare_home().await;
    let diff = answer.comparison.as_ref().unwrap();
    assert_eq!(diff.units.len(), 1);
    assert_eq!(
        diff.units[0].path,
        IntentPath::Instructions(InstructionsFile::Owner)
    );
    assert!(diff.units[0].unavailable.is_none());
    assert!(!diff.units[0].files.is_empty());
    assert!(diff.next().is_none());
    std::fs::remove_file(&owner).unwrap();

    // An invalid entry in `profiles/` keeps `profiles/` from being listed, without failing the
    // comparison of `config.toml` or suggesting registration.
    let profiles = root.path().join("profiles");
    std::fs::create_dir_all(&profiles).unwrap();
    let misnamed = profiles.join("two words.md");
    std::fs::write(&misnamed, "invalid name").unwrap();
    let mut document = configuration();
    document["run"] = serde_json::json!({"max_rounds": 42});
    std::fs::write(
        root.path().join("config.toml"),
        toml::to_string(&document).unwrap(),
    )
    .unwrap();

    let answer = compare_home().await;
    let diff = answer.comparison.as_ref().unwrap();
    assert_eq!(
        diff.profiles_unreadable,
        Some(EntryError {
            path: misnamed,
            problem: EntryProblem::NotProfileName,
        })
    );
    assert_eq!(diff.units.len(), 1);
    assert_eq!(diff.units[0].path, IntentPath::Configuration);
    assert!(diff.units[0].unavailable.is_none());
    assert!(diff.next().is_none());
    assert!(answer.document().contains("### `profiles`"));
}

#[tokio::test]
async fn a_home_without_config_toml_is_unusable_to_status_and_apply_and_a_removal_to_history() {
    let root = tempfile::tempdir().unwrap();
    let (development, registry, _) = home(root.path()).await;
    let cancel = CancellationToken::new();
    let compare = |from, to| {
        let query = HistoryQuery::Compare { from, to };
        let history = development.history(&registry, query, &cancel);
        async { history.await.unwrap().comparison.unwrap() }
    };
    let config = root.path().join("config.toml");
    std::fs::remove_file(&config).unwrap();

    let (status, _) = development.status(&registry).await.unwrap();
    assert_eq!(
        status.configuration.home,
        HomeState::Unusable(EntryError {
            path: config,
            problem: EntryProblem::Missing,
        })
    );
    let failed = development
        .apply(&registry, Initiator::Owner { reason: None }, &cancel)
        .await
        .err()
        .unwrap();
    assert!(matches!(&*failed.error, DevelopmentError::Preparation(_)));

    // The comparison shows the file as removed, and a rewind can bring it back.
    let changes = compare(None, HistoryPoint::Home).await;
    assert_eq!(changes.units.len(), 1);
    assert_eq!(changes.units[0].path, IntentPath::Configuration);
    assert!(changes.units[0].unavailable.is_none());
    assert!(changes.next().is_none());
    let preview = compare(Some(HistoryPoint::Home), HistoryPoint::Registered).await;
    assert!(matches!(
        preview.next().unwrap().first.as_slice(),
        [Step::Call(CallStep::Rewind(rewind))]
            if rewind.paths == Some(vec![IntentPath::Configuration]) && !rewind.overwrite
    ));
}

#[tokio::test]
async fn rename_refuses_a_dangling_symlink_at_the_destination() {
    let root = tempfile::tempdir().unwrap();
    let (development, registry, store) = home(root.path()).await;
    source_fixture(
        root.path(),
        &store,
        &development,
        &registry,
        "alpha",
        b"one",
    )
    .await;
    let destination = root.path().join("plugins/beta");
    std::os::unix::fs::symlink("nowhere", &destination).unwrap();
    let failed = development
        .rename(
            &registry,
            &"alpha".parse().unwrap(),
            &"beta".parse().unwrap(),
            Initiator::Owner { reason: None },
            &CancellationToken::new(),
        )
        .await
        .err()
        .unwrap();
    assert!(matches!(
        &*failed.error,
        DevelopmentError::DirectoryExists { name } if name.as_str() == "beta"
    ));
    assert!(root.path().join("plugins/alpha").is_dir());
    assert!(
        std::fs::symlink_metadata(&destination)
            .unwrap()
            .is_symlink()
    );
}
