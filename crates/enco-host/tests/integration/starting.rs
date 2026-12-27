//! What a start that fails leaves to do: the home that founds a Space is repaired where it is, and
//! what is registered is repaired where Enco starts.
use crate::support::*;
use enco_core::*;
use enco_host::{
    FullNodeStore, LIFELINE,
    development::*,
    status::{FixTarget, OwnerAction, Step},
};
use enco_kernel::*;
use std::{path::Path, sync::Arc};

fn runtime() -> Arc<ScriptedRuntime> {
    let provider = ScriptedProvider::new(vec![]);
    factory_runtime(fixture(provider.clone(), provider))
}

/// Start the home at `root` on a host that requires one tool more of the profiles that ask for
/// its lifeline.
async fn start_stricter(
    root: &Path,
    store: Arc<FullNodeStore>,
    document: serde_json::Value,
) -> Result<Arc<Registry>, Box<Failed>> {
    let mut deps = registry_deps(store.clone(), runtime(), FACTORY_BYTES);
    deps.lifeline.push("another".into());
    let started = try_open_home(root, store, deps, document).await;
    started.map(|(_, registry)| registry)
}

/// A configuration that the stricter host does not take.
fn refused_by_stricter() -> serde_json::Value {
    let mut document = configuration();
    document["profile"]["default"]["tools"] = serde_json::json!(LIFELINE);
    document
}

/// The home is what a first start registers, so it is repaired there. Once it is registered, no
/// change of it reaches a node that does not start.
#[tokio::test]
async fn a_table_the_host_does_not_take_is_repaired_in_the_home_only_before_it_is_registered() {
    let document = refused_by_stricter();
    let restart = Step::AskOwner(OwnerAction::Restart);

    let root = tempfile::tempdir().unwrap();
    let store = Arc::new(open_store(root.path()).await);
    let failed = start_stricter(root.path(), store, document.clone()).await;
    let failed = failed.err().unwrap();
    assert!(matches!(
        &*failed,
        Failed::FirstStart(ApplyFailure::Common(CommonError::Registry(RegistryError::Rejected(causes))))
            if matches!(&causes[..], [Cause::Table { .. }])
    ));
    let table = FixTarget::Table {
        scope: Scope::Space,
        name: "profile.default".into(),
    };
    assert_eq!(failed.next().first, [Step::Fix(table), restart.clone()]);

    let root = tempfile::tempdir().unwrap();
    let (_, registry, store) =
        scripted_home(root.path(), runtime(), document.clone(), vec![]).await;
    drop(registry);
    let failed = start_stricter(root.path(), store, document).await;
    let failed = failed.err().unwrap();
    assert!(matches!(
        &*failed,
        Failed::Start(CommonError::Registry(RegistryError::Rejected(causes)))
            if matches!(&causes[..], [Cause::Table { .. }])
    ));
    let registered = Step::AskOwner(OwnerAction::RepairRegistered);
    assert_eq!(failed.next().first, [registered, restart]);
}

/// Another node registered the fix, and this node holds it. A host reads what the node runs
/// before it follows anything, so the one the node last ran on has to take the fix up first.
#[tokio::test]
async fn a_node_that_ran_takes_up_a_fix_with_the_host_it_last_ran_on() {
    let document = refused_by_stricter();
    let root = tempfile::tempdir().unwrap();
    let (_, registry, store) =
        scripted_home(root.path(), runtime(), document.clone(), vec![]).await;
    drop(registry);
    let fix = configuration_registration(
        &store,
        store.node().id,
        next_registration(&store).await,
        Initiator::Owner { reason: None },
        configuration(),
    )
    .await;
    let decision = store.register(CommandId::new(), &fix).await.unwrap();
    assert!(matches!(decision, RegistrationDecision::Accepted { .. }));

    let failed = start_stricter(root.path(), store.clone(), document.clone()).await;
    assert!(matches!(*failed.err().unwrap(), Failed::Start(_)));

    let deps = registry_deps(store.clone(), runtime(), FACTORY_BYTES);
    drop(open_home(root.path(), store.clone(), deps, document.clone()).await);
    let registry = start_stricter(root.path(), store, document).await.unwrap();
    assert_eq!(registry.view().config.registration, fix.id);
}

/// Enco does not run, so nothing can be asked of it: a restart takes up the registration whose
/// decision the first start did not see.
#[tokio::test]
async fn a_first_registration_without_a_decision_is_taken_up_by_a_restart() {
    let root = tempfile::tempdir().unwrap();
    let store = Arc::new(open_store(root.path()).await);
    let sql = rusqlite::Connection::open(root.path().join("enco.db")).unwrap();
    sql.execute_batch("CREATE TRIGGER reject_registration BEFORE INSERT ON registrations BEGIN SELECT RAISE(FAIL, 'registration unavailable'); END").unwrap();
    let deps = registry_deps(store.clone(), runtime(), FACTORY_BYTES);
    let failed = try_open_home(root.path(), store.clone(), deps, configuration()).await;
    let failed = failed.err().unwrap();
    assert!(failed.decision_unknown());
    let restart = Step::AskOwner(OwnerAction::Restart);
    assert_eq!(failed.next().first, [restart]);

    sql.execute_batch("DROP TRIGGER reject_registration")
        .unwrap();
    close(store).await;
    let store = Arc::new(open_store(root.path()).await);
    let deps = registry_deps(store.clone(), runtime(), FACTORY_BYTES);
    let (_, registry) = open_home(root.path(), store, deps, configuration()).await;
    let status = registry.status().await.unwrap();
    assert_eq!(status.recent_registrations.len(), 1);
    assert!(status.behind.is_none());
}
