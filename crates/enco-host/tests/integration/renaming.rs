//! Renaming a plugin registers the name, and its directory follows: when it moves, what it takes
//! along, and what a rename that is not registered leaves to do.
#![expect(
    clippy::unwrap_used,
    reason = "helpers outside #[test] functions fail the test by panicking"
)]
use crate::support;

use enco_core::*;
use enco_host::{
    SqliteStore,
    development::*,
    status::{CallStep, OwnerAction, Step},
};
use enco_kernel::*;
use std::{path::Path, sync::Arc};
use support::*;
use tokio_util::sync::CancellationToken;

/// The home at `root`, whose plugin source `one` loads.
async fn home(root: &Path) -> (Arc<Development>, Arc<Registry>, Arc<SqliteStore>) {
    let provider = ScriptedProvider::new(vec![]);
    let runtime = factory_runtime(fixture(provider.clone(), provider.clone()));
    runtime.insert(b"one", fixture(provider.clone(), provider));
    scripted_home(root, runtime, configuration(), vec![]).await
}

/// That home with the plugin `name` registered from its directory, which then gets a draft.
async fn home_with(root: &Path, name: &str) -> (Arc<Development>, Arc<Registry>, Arc<SqliteStore>) {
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

/// A rename changes the name and nothing the directory holds, so a draft goes with the directory
/// and does not conflict, wherever the rename was registered.
#[tokio::test]
async fn a_draft_follows_a_rename_registered_elsewhere() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (development, registry, store) = home_with(root, "extra").await;
    let latest = registry.registered_intent(None).await.unwrap();
    let change = PluginChange::Renamed {
        name: "other".parse().unwrap(),
    };
    let elsewhere = plugin_registration(&store, [(latest.plugins["extra"].id, change)]).await;
    let decided = store.register(CommandId::new(), &elsewhere).await.unwrap();
    assert!(matches!(decided, RegistrationDecision::Accepted { .. }));
    // Every operation has the home follow first. The same rename then finds no such plugin.
    let again = rename(&development, &registry, "extra", "other").await;
    assert!(matches!(
        again.err().unwrap().common(),
        Some(CommonError::Registry(RegistryError::UnknownPlugin(name))) if name.as_str() == "extra"
    ));
    assert_eq!(drafted(root), ["other"]);
    let (status, _) = development.status(&registry).await.unwrap();
    assert!(!status.plugins.contains_key("extra"));
    assert!(matches!(
        status.plugins["other"].home.code,
        Some(HomeState::Modified { .. })
    ));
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
