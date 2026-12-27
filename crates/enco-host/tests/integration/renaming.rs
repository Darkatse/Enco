//! Renaming a plugin registers its name wherever the plugin is named, and the home follows: what
//! changes, what stays unregistered, and what a rename that is not registered leaves to do. What
//! was registered before a rename keeps the plugin it named, whoever has the name by now.
#![expect(
    clippy::unwrap_used,
    reason = "helpers outside #[test] functions fail the test by panicking"
)]
use crate::support;

use enco_core::*;
use enco_host::{
    FullNodeStore,
    development::*,
    status::{CallStep, OwnerAction, Step},
};
use enco_kernel::*;
use std::{path::Path, sync::Arc};
use support::*;
use tokio_util::sync::CancellationToken;

/// The home at `root`, whose plugin source `one` loads.
async fn home(root: &Path) -> (Arc<Development>, Arc<Registry>, Arc<FullNodeStore>) {
    let provider = ScriptedProvider::new(vec![]);
    let runtime = factory_runtime(fixture(provider.clone(), provider.clone()));
    runtime.insert(b"one", fixture(provider.clone(), provider));
    scripted_home(root, runtime, configuration(), vec![]).await
}

/// That home with the plugin `name` registered from its directory, which then gets a draft.
async fn home_with(
    root: &Path,
    name: &str,
) -> (Arc<Development>, Arc<Registry>, Arc<FullNodeStore>) {
    let (development, registry, store) = home(root).await;
    source_fixture(root, &store, &development, &registry, name, b"one").await;
    std::fs::write(root.join("plugins").join(name).join("draft.rs"), "// Draft").unwrap();
    (development, registry, store)
}

async fn rename(
    development: &Development,
    registry: &Registry,
    name: &str,
    to: &str,
) -> Result<Registered, Box<Failed>> {
    let (name, to) = (name.parse().unwrap(), to.parse().unwrap());
    let owner = Initiator::Owner { reason: None };
    let never = CancellationToken::new();
    development
        .rename(registry, &name, &to, owner, &never)
        .await
}

async fn apply(development: &Development, registry: &Registry) -> Option<Registered> {
    let owner = Initiator::Owner { reason: None };
    let never = CancellationToken::new();
    let applied = development.apply(registry, owner, &never).await.unwrap();
    applied.registered()
}

/// The plugin directories of the home at `root` that hold a draft.
fn drafted(root: &Path) -> Vec<String> {
    let directories = std::fs::read_dir(root.join("plugins")).unwrap();
    directories
        .map(|entry| entry.unwrap())
        .filter(|entry| entry.path().join("draft.rs").exists())
        .map(|entry| entry.file_name().into_string().unwrap())
        .collect()
}

/// The directory stays where it is until the new name is registered. A rename whose decision was
/// not known may turn out registered once Enco restarts, and the directory follows it then.
#[tokio::test]
async fn the_directory_follows_a_rename_only_once_it_is_registered() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (development, registry, store) = home_with(root, "extra").await;
    let sql = rusqlite::Connection::open(root.join("enco.db")).unwrap();
    sql.execute_batch("CREATE TRIGGER reject_registration BEFORE INSERT ON registrations BEGIN SELECT RAISE(FAIL, 'registration unavailable'); END").unwrap();
    let unknown = rename(&development, &registry, "extra", "other").await;
    let unknown = unknown.err().unwrap();
    assert!(unknown.decision_unknown());
    assert_eq!(unknown.next().first, [Step::Call(CallStep::Recheck)]);
    assert_eq!(drafted(root), ["extra"]);
    // The control plane has stopped, so what it now refuses is known not to be registered.
    let refused = rename(&development, &registry, "extra", "another").await;
    let refused = refused.err().unwrap();
    assert!(!refused.decision_unknown());
    assert!(matches!(
        refused.next().first.as_slice(),
        [
            Step::AskOwner(OwnerAction::Restart),
            Step::Call(CallStep::Rename { .. })
        ]
    ));
    assert_eq!(drafted(root), ["extra"]);
    sql.execute_batch("DROP TRIGGER reject_registration")
        .unwrap();
    drop(sql);
    close(store).await;
    drop((development, registry));
    let (_development, registry, _store) = home(root).await;
    let latest = registry.registered_intent(None).await.unwrap();
    assert!(latest.plugins.contains_key("other"));
    assert_eq!(drafted(root), ["other"]);
}

/// `config.toml` names the plugin that answers, in its table and in the endpoint, and is renamed in
/// as it is written; the endpoint calls what it called, so no call is made to try it. What the
/// home has not registered stays so: a draft of `config.toml` with the new name in it, and a new
/// plugin that could not be built.
#[tokio::test]
async fn a_rename_reaches_every_place_that_names_the_plugin_and_nothing_else() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let provider = ScriptedProvider::new(vec![reply("probe")]);
    let runtime = factory_runtime(fixture(provider.clone(), provider.clone()));
    runtime.insert(b"one", fixture(provider.clone(), provider));
    let mut document = configuration();
    let (development, registry, store) =
        scripted_home(root, runtime, document.clone(), vec![]).await;
    source_fixture(root, &store, &development, &registry, "extra", b"one").await;
    document["endpoint"]["reply"]["plugin"] = "extra".into();
    document["plugin"] = serde_json::json!({"extra": {"config": {"label": "own"}}});
    let written = format!("# Mine\n{}", toml::to_string(&document).unwrap());
    let file = root.join("config.toml");
    std::fs::write(&file, &written).unwrap();
    assert!(apply(&development, &registry).await.is_some());
    let id = registry.registered_intent(None).await.unwrap().plugins["extra"].id;

    // Not registered: a table that names the plugin again and is not complete, and a source.
    let draft = format!("{written}\n[endpoint.draft] # to be continued\nplugin = \"extra\"\n");
    std::fs::write(&file, &draft).unwrap();
    std::fs::create_dir(root.join("plugins/new")).unwrap();
    std::fs::write(root.join("plugins/new/lib.rs"), "not Rust").unwrap();
    let renamed = rename(&development, &registry, "extra", "other")
        .await
        .unwrap();

    let name = "other".parse().unwrap();
    let registration = renamed.registration;
    assert_eq!(
        registration.plugins,
        [(id, PluginChange::Renamed { name })].into()
    );
    let source = registration.configuration.unwrap().source;
    let registered = store.get_blob(&source).await.unwrap();
    let with_new_name = |text: &str| text.replace("extra", "other");
    assert_eq!(registered, with_new_name(&written).into_bytes());
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        with_new_name(&draft)
    );
    assert!(renamed.unfollowed.is_none());
    assert!(renamed.probes.is_empty());
    let (status, _) = development.status(&registry).await.unwrap();
    assert!(matches!(
        status.configuration.home,
        HomeState::Modified { .. }
    ));
    let other = &status.plugins["other"].home;
    assert_eq!(other.code, Some(HomeState::Registered));
    assert_eq!(other.settings, SettingsComparison::Same);
    assert_eq!(status.plugins["new"].home.code, Some(HomeState::Added));
}

/// A rename changes the name and nothing else, so a draft goes along with it and does not conflict,
/// wherever the rename was registered: that of the directory, which may be its removal, and that of
/// `config.toml`, which may be the only one to name the plugin.
#[tokio::test]
async fn a_draft_follows_a_rename_registered_elsewhere() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (development, registry, store) = home(root).await;
    for name in ["extra", "removed"] {
        source_fixture(root, &store, &development, &registry, name, b"one").await;
    }
    std::fs::write(root.join("plugins/extra/draft.rs"), "// Draft").unwrap();
    std::fs::remove_dir_all(root.join("plugins/removed")).unwrap();
    let file = root.join("config.toml");
    let registered = std::fs::read_to_string(&file).unwrap();
    let draft = |name: &str| format!("{registered}\n[plugin.{name}.config]\nlabel = \"draft\"\n");
    std::fs::write(&file, draft("extra")).unwrap();
    let latest = registry.registered_intent(None).await.unwrap();
    let renamed = |from: &str, to: &str| {
        let name = to.parse().unwrap();
        (latest.plugins[from].id, PluginChange::Renamed { name })
    };
    let renamed = [
        renamed("extra", "other"),
        renamed("removed", "still-removed"),
    ];
    let elsewhere = plugin_registration(&store, renamed).await;
    let decided = store.register(CommandId::new(), &elsewhere).await.unwrap();
    assert!(matches!(decided, RegistrationDecision::Accepted { .. }));
    // Every operation has the home follow first. The same rename then finds no such plugin.
    let again = rename(&development, &registry, "extra", "other").await;
    assert!(matches!(
        again.err().unwrap().common(),
        Some(CommonError::Registry(RegistryError::UnknownPlugin(name))) if name.as_str() == "extra"
    ));
    assert_eq!(drafted(root), ["other"]);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), draft("other"));
    let (status, _) = development.status(&registry).await.unwrap();
    assert!(!status.plugins.contains_key("extra"));
    assert!(matches!(
        status.configuration.home,
        HomeState::Modified { .. }
    ));
    assert!(matches!(
        status.plugins["other"].home.code,
        Some(HomeState::Modified { .. })
    ));
    assert_eq!(
        status.plugins["still-removed"].home.code,
        Some(HomeState::Removed)
    );
    assert!(!root.join("plugins/still-removed").exists());
}

/// Another node renames one plugin after the other, and then the first again. A draft of
/// `config.toml` here takes each new name and never conflicts, so it can be registered in the end.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_draft_follows_every_rename_of_another_node() {
    let provider = ScriptedProvider::new(vec![]);
    let (_mesh, first, second) = space::two_nodes(provider.clone(), provider.clone()).await;
    for node in [&first, &second] {
        let code = fixture(provider.clone(), provider.clone());
        node.runtime.insert(b"one", code);
    }
    let (there, here) = (first.kernel.registry(), second.kernel.registry());
    for name in ["extra", "other"] {
        let (root, store) = (first.root(), &first.store);
        source_fixture(root, store, &first.development, there, name, b"one").await;
    }
    let bare = std::fs::read_to_string(first.root().join("config.toml")).unwrap();
    let table = |name, label| format!("\n[plugin.{name}.config]\nlabel = \"{label}\"\n");
    let registered = format!("{bare}{}", table("extra", "own"));
    std::fs::write(first.root().join("config.toml"), registered).unwrap();
    assert!(apply(&first.development, there).await.is_some());
    space::home_followed(&second, &first).await;

    let file = second.root().join("config.toml");
    let draft = |extra, other| format!("{bare}{}{}", table(extra, "draft"), table(other, "draft"));
    std::fs::write(&file, draft("extra", "other")).unwrap();
    for (name, to, drafted) in [
        ("extra", "third", draft("third", "other")),
        ("other", "fourth", draft("third", "fourth")),
        ("third", "fifth", draft("fifth", "fourth")),
    ] {
        rename(&first.development, there, name, to).await.unwrap();
        space::home_followed(&second, &first).await;
        assert_eq!(std::fs::read_to_string(&file).unwrap(), drafted);
        let (status, _) = second.development.status(here).await.unwrap();
        assert!(matches!(
            status.configuration.home,
            HomeState::Modified { .. }
        ));
    }
    let registered = apply(&second.development, here).await.unwrap();
    assert_eq!(registered.registration.plugins.len(), 2);
    second.stop().await;
    first.stop().await;
}

/// Names are not rewound. A rewind over a rename leaves the plugin its settings under the name it
/// has now, so there is nothing to write where only names changed since, and each plugin has its
/// own back where the two exchanged names. The registration itself shows what it changed.
#[tokio::test]
async fn a_rewind_over_renames_names_each_plugin_as_it_is_called_now() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (development, registry, store) = home(root).await;
    for name in ["extra", "other"] {
        source_fixture(root, &store, &development, &registry, name, b"one").await;
    }
    let file = root.join("config.toml");
    let bare = std::fs::read_to_string(&file).unwrap();
    let settings = |first: &str, second: &str| {
        let table = |name, label| format!("\n[plugin.{name}.config]\nlabel = \"{label}\"\n");
        format!("{bare}{}{}", table(first, "first"), table(second, "second"))
    };
    std::fs::write(&file, settings("extra", "other")).unwrap();
    let registered = apply(&development, &registry).await.unwrap();
    let target: RegistrationRef = registered.registration.id.into();
    let never = CancellationToken::new();
    let compare = async |from, to| {
        let query = HistoryQuery::Compare { from, to };
        let history = development.history(&registry, query, &never).await;
        let units = history.unwrap().comparison().units;
        units.into_iter().map(|unit| unit.path).collect::<Vec<_>>()
    };
    let rewind = async || {
        let arguments = RewindArguments {
            registration: target.clone(),
            paths: None,
            overwrite: false,
        };
        let rewound = development.rewind(&registry, arguments, &never).await;
        rewound.unwrap().written
    };

    let renamed = rename(&development, &registry, "extra", "third").await;
    let renamed = HistoryPoint::Registration(renamed.unwrap().registration.id.into());
    let changed = compare(None, renamed).await;
    assert_eq!(changed, [IntentPath::Configuration]);
    let to_target = HistoryPoint::Registration(target.clone());
    let differs = compare(Some(HistoryPoint::Home), to_target).await;
    assert_eq!(differs, []);
    assert_eq!(rewind().await, []);

    for (name, to) in [("other", "extra"), ("third", "other")] {
        rename(&development, &registry, name, to).await.unwrap();
    }
    std::fs::write(&file, &bare).unwrap();
    assert!(apply(&development, &registry).await.is_some());
    assert_eq!(rewind().await, [IntentPath::Configuration]);
    let rewound = std::fs::read_to_string(&file).unwrap();
    assert_eq!(rewound, settings("other", "extra"));
}

/// The name a rename frees may be another plugin's in the same target. A node that comes to run it
/// calls that plugin's service for the first time, though the name and the endpoint are those of a
/// call it made; the renamed plugin's it made already.
#[tokio::test]
async fn a_plugin_that_takes_a_freed_name_is_called_as_itself() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let answering = || ScriptedProvider::new(vec![reply("probe")]);
    let (one, two) = (answering(), answering());
    let runtime = factory_runtime(fixture(one.clone(), one.clone()));
    runtime.insert(b"one", fixture(one.clone(), one.clone()));
    runtime.insert(b"two", fixture(two.clone(), two.clone()));
    let mut document = configuration();
    let (development, registry, store) =
        scripted_home(root, runtime, document.clone(), vec![]).await;
    source_fixture(root, &store, &development, &registry, "extra", b"one").await;
    document["endpoint"]["reply"]["plugin"] = "extra".into();
    let written = toml::to_string(&document).unwrap();
    std::fs::write(root.join("config.toml"), written).unwrap();
    assert!(apply(&development, &registry).await.is_some());
    let calls = || [&one, &two].map(|provider| provider.requests.lock().unwrap().len());
    assert_eq!(calls(), [1, 0]);

    document["endpoint"]["reply"]["plugin"] = "other".into();
    document["endpoint"]["second"] = document["endpoint"]["reply"].clone();
    document["endpoint"]["second"]["plugin"] = "extra".into();
    document["profile"]["default"]["reply"] = serde_json::json!(["reply", "second"]);
    let latest = registry.registered_intent(None).await.unwrap();
    let renamed = PluginChange::Renamed {
        name: "other".parse().unwrap(),
    };
    let created = PluginChange::Created {
        name: "extra".parse().unwrap(),
        code: source_code(&store, b"two").await,
        settings: PluginSettings::default(),
    };
    let plugins = [
        (latest.plugins["extra"].id, renamed),
        (PluginId::new(), created),
    ];
    let mut elsewhere = plugin_registration(&store, plugins).await;
    elsewhere.configuration = Some(configuration_source(&store, document).await);
    let decided = store.register(CommandId::new(), &elsewhere).await.unwrap();
    assert!(matches!(decided, RegistrationDecision::Accepted { .. }));
    catch_up(&registry).await.unwrap();
    assert_eq!(calls(), [1, 1]);
}

/// A directory that was moved may be a rename, or a plugin removed and another added, and an apply
/// does not guess. The rename says which, and takes the directory where it is, with its draft.
#[tokio::test]
async fn a_directory_moved_ahead_of_its_rename_is_taken_where_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (development, registry, _store) = home_with(root, "extra").await;
    std::fs::rename(root.join("plugins/extra"), root.join("plugins/other")).unwrap();
    let owner = Initiator::Owner { reason: None };
    let never = CancellationToken::new();
    let asked = development.apply(&registry, owner, &never).await;
    let (name, to) = ("extra".parse().unwrap(), "other".parse().unwrap());
    assert_eq!(
        asked.err().unwrap().next().first,
        [Step::Call(CallStep::Rename { name, to })]
    );
    rename(&development, &registry, "extra", "other")
        .await
        .unwrap();
    assert_eq!(drafted(root), ["other"]);
    let (status, _) = development.status(&registry).await.unwrap();
    assert!(!status.plugins.contains_key("extra"));
    assert!(matches!(
        status.plugins["other"].home.code,
        Some(HomeState::Modified { .. })
    ));
}

/// The host fixes the names of the plugins it ships, also of one whose directory replaces its code,
/// so there is nothing to do about such a rename.
#[tokio::test]
async fn a_factory_plugin_keeps_its_name() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (development, registry, store) = home(root).await;
    for replaced in [false, true] {
        if replaced {
            source_fixture(root, &store, &development, &registry, "fixture", b"one").await;
        }
        let failed = rename(&development, &registry, "fixture", "other").await;
        let failed = failed.err().unwrap();
        assert!(matches!(
            &*failed,
            Failed::Rename { cause: RenameFailure::Factory(name), .. } if name.as_str() == "fixture"
        ));
        assert!(failed.next().first.is_empty());
    }
}

#[tokio::test]
async fn rename_refuses_a_dangling_symlink_at_the_destination() {
    let root = tempfile::tempdir().unwrap();
    let (development, registry, _store) = home_with(root.path(), "alpha").await;
    let destination = root.path().join("plugins/beta");
    std::os::unix::fs::symlink("nowhere", &destination).unwrap();
    let failed = rename(&development, &registry, "alpha", "beta").await;
    let failed = failed.err().unwrap();
    assert!(matches!(
        &*failed,
        Failed::Rename { cause: RenameFailure::DirectoryExists(name), .. } if name.as_str() == "beta"
    ));
    assert!(root.path().join("plugins/alpha").is_dir());
    assert!(
        std::fs::symlink_metadata(&destination)
            .unwrap()
            .is_symlink()
    );
}
