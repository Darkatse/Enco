//! A database has one open store; its Space is founded once, a store opens only once it is, and
//! only a Space of this host's version opens.
use crate::support;
use enco_core::{CommandId, Initiator, RegistrationId};
use enco_host::{OpenStoreError, SpaceStore};
use enco_kernel::{ControlError, Store, StoreError, SubmitError};
use enco_space::SPACE_VERSION;
use rusqlite::Connection;
use std::{
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

#[tokio::test]
async fn a_store_opens_once_its_space_is_founded_and_founding_again_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let open = || support::serve(dir.path());
    let unnamed = || {
        Err(OpenStoreError::Store(StoreError::backend(
            "no name is given",
        )))
    };
    assert!(matches!(open().await, Err(OpenStoreError::NotFounded)));
    // Founding creates the database: neither the refusal nor a founding without a name did.
    let nameless = SpaceStore::found(&support::store_paths(dir.path()), unnamed).await;
    assert!(nameless.is_err());
    assert!(!dir.path().join("enco.db").exists());
    let founder = support::found(dir.path()).await;
    assert_eq!(founder.name.as_str(), support::NODE);
    let store = open().await.unwrap();
    let node = store.node();
    assert_eq!((node.id, &node.name), (founder.node, &founder.name));
    let control = store.control_plane().await.unwrap();
    assert_eq!(control.members, std::slice::from_ref(&founder));
    let applied = store.applied().borrow().unwrap();
    store.close().await.unwrap();
    drop(store);
    // A founded Space is left as it is: it asks for no name, and no replica runs to write entries.
    let again = SpaceStore::found(&support::store_paths(dir.path()), unnamed)
        .await
        .unwrap();
    assert_eq!(again, founder);
    let store = open().await.unwrap();
    // The one entry since is the one this opening's replica wrote when it came to lead.
    assert_eq!(*store.applied().borrow(), Some(applied + 1));
    store.close().await.unwrap();
    let db = Connection::open(dir.path().join("enco.db")).unwrap();
    let version: u32 = db
        .query_row("SELECT version FROM space", [], |row| row.get(0))
        .unwrap();
    assert_eq!(version, SPACE_VERSION.0);
    let decisions: u32 = db
        .query_row("SELECT COUNT(*) FROM decisions", [], |row| row.get(0))
        .unwrap();
    assert_eq!(decisions, 1);
}

#[tokio::test]
async fn a_space_of_another_version_does_not_open() {
    let dir = tempfile::tempdir().unwrap();
    support::open_store(dir.path()).await.close().await.unwrap();
    let db = Connection::open(dir.path().join("enco.db")).unwrap();
    let other = SPACE_VERSION.0 + 1;
    db.execute("UPDATE space SET version = ?", [other]).unwrap();
    let log_and_vote = |db: &Connection| -> (i64, String) {
        db.query_row(
            "SELECT (SELECT COUNT(*) FROM consensus_log), vote FROM consensus_log_state",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap()
    };
    let before = log_and_vote(&db);
    assert!(matches!(
        support::serve(dir.path()).await,
        Err(OpenStoreError::SpaceVersion { found, expected })
            if found == other && expected == SPACE_VERSION.0
    ));
    // The refusal came before the replica started: it neither voted nor wrote an entry.
    assert_eq!(log_and_vote(&db), before);
}

// Several workers, so that a task of the replica still ending would run beside the next opening;
// and children spawned all the while, which must not carry the hold along.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_database_has_one_open_store_and_a_closed_one_has_let_go_of_it() {
    let dir = tempfile::tempdir().unwrap();
    support::found(dir.path()).await;
    let open = || support::serve(dir.path());
    let done = Arc::new(AtomicBool::new(false));
    let spawning = [(); 2].map(|()| {
        let done = done.clone();
        std::thread::spawn(move || {
            while !done.load(Ordering::Relaxed) {
                Command::new("true").status().unwrap();
            }
        })
    });
    for _ in 0..200 {
        let store = open().await.unwrap();
        assert!(matches!(open().await, Err(OpenStoreError::InUse)));
        store.close().await.unwrap();
    }
    done.store(true, Ordering::Relaxed);
    for thread in spawning {
        thread.join().unwrap();
    }
}

// Several workers, as the daemon has. On one, the replica's tasks end before the command's
// sender runs again, and none of this could fail.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_replica_that_fails_to_apply_a_command_has_stopped_when_the_command_returns() {
    for _ in 0..8 {
        let dir = tempfile::tempdir().unwrap();
        let store = support::open_store(dir.path()).await;
        let db = Connection::open(dir.path().join("enco.db")).unwrap();
        db.execute_batch("CREATE TRIGGER reject_registration BEFORE INSERT ON registrations BEGIN SELECT RAISE(FAIL, 'registration unavailable'); END").unwrap();
        let first = support::configuration_registration(
            &store,
            store.member().node,
            RegistrationId(1),
            Initiator::Owner { reason: None },
            support::configuration(),
        )
        .await;
        // The replica takes the command, fails to apply it, and says what failed.
        let Err(SubmitError::Control(ControlError::DecisionUnknown { reason, .. })) =
            store.register(CommandId::new(), &first).await
        else {
            panic!("the command was decided");
        };
        assert!(reason.contains("registration unavailable"), "{reason}");
        // It has stopped by now: the store says why, and it takes nothing more.
        let Some(enco_kernel::Unavailable::Stopped { reason }) =
            store.space().unavailable().unwrap()
        else {
            panic!("the control plane did not stop");
        };
        assert!(reason.contains("registration unavailable"), "{reason}");
        assert!(matches!(
            store.register(CommandId::new(), &first).await,
            Err(SubmitError::Control(ControlError::Unavailable(
                enco_kernel::Unavailable::Stopped { .. }
            )))
        ));
        store.close().await.unwrap();
    }
}
