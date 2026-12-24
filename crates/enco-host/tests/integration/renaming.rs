//! Renaming a plugin moves its directory and registers the name: what keeps the directory where it
//! is, and what a rename that failed after moving it leaves to do.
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

/// A home in which the plugin `name` is registered from source.
async fn home_with(root: &Path, name: &str) -> (Arc<Development>, Arc<Registry>, Arc<SqliteStore>) {
    let provider = ScriptedProvider::new(vec![]);
    let runtime = factory_runtime(fixture(provider.clone(), provider.clone()));
    runtime.insert(b"one", fixture(provider.clone(), provider));
    let (development, registry, store) =
        scripted_home(root, runtime, configuration(), vec![]).await;
    source_fixture(root, &store, &development, &registry, name, b"one").await;
    (development, registry, store)
}

/// A rename whose decision is not known may be registered: the next steps leave the moved
/// directory where it is and repeat nothing.
#[tokio::test]
async fn a_rename_whose_decision_is_unknown_is_not_repeated_and_moves_nothing_back() {
    let root = tempfile::tempdir().unwrap();
    let (development, registry, _store) = home_with(root.path(), "extra").await;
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
async fn rename_refuses_a_dangling_symlink_at_the_destination() {
    let root = tempfile::tempdir().unwrap();
    let (development, registry, _store) = home_with(root.path(), "alpha").await;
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
