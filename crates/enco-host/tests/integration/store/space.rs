//! A database has one open store; opening it founds its Space once, and only a Space of this
//! host's version opens.
use crate::support;
use enco_core::{CommandId, Initiator, RegistrationId};
use enco_host::SqliteStore;
use enco_kernel::{Store, StoreError};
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
async fn a_space_is_founded_once_however_often_its_store_opens() {
    let dir = tempfile::tempdir().unwrap();
    for _ in 0..3 {
        support::open_store(dir.path()).await.close().await.unwrap();
    }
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
    let voter = |db: &Connection| -> (i64, String) {
        db.query_row(
            "SELECT (SELECT COUNT(*) FROM consensus_log), vote FROM consensus_state",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap()
    };
    let before = voter(&db);
    assert!(matches!(
        SqliteStore::open(
            support::store_paths(dir.path()),
            dir.path().join("workspace")
        )
        .await,
        Err(StoreError::SpaceVersion { found, expected })
            if found == other && expected == SPACE_VERSION.0
    ));
    // The refusal came before the voter started: it neither voted nor wrote an entry.
    assert_eq!(voter(&db), before);
}

// Several workers, so that a task of the voter still ending would run beside the next opening;
// and children spawned all the while, which must not carry the hold along.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_database_has_one_open_store_and_a_closed_one_has_let_go_of_it() {
    let dir = tempfile::tempdir().unwrap();
    let open = || {
        SqliteStore::open(
            support::store_paths(dir.path()),
            dir.path().join("workspace"),
        )
    };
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
        assert!(matches!(open().await, Err(StoreError::InUse)));
        store.close().await.unwrap();
    }
    done.store(true, Ordering::Relaxed);
    for thread in spawning {
        thread.join().unwrap();
    }
}

// Several workers, as the daemon has. On one, the voter's tasks end before the command's sender
// runs again, and none of this could fail.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_voter_that_fails_to_apply_a_command_has_stopped_when_the_command_returns() {
    for _ in 0..8 {
        let dir = tempfile::tempdir().unwrap();
        let store = support::open_store(dir.path()).await;
        let db = Connection::open(dir.path().join("enco.db")).unwrap();
        db.execute_batch("CREATE TRIGGER reject_registration BEFORE INSERT ON registrations BEGIN SELECT RAISE(FAIL, 'registration unavailable'); END").unwrap();
        let first = support::configuration_registration(
            RegistrationId(1),
            Initiator::Owner { reason: None },
            support::configuration(),
        );
        // The voter takes the command, fails to apply it, and says what failed.
        let Err(StoreError::Undecided { reason, .. }) =
            store.register(CommandId::new(), &first).await
        else {
            panic!("the command was decided");
        };
        assert!(reason.contains("registration unavailable"), "{reason}");
        // It has stopped by now: the status reads why, and it takes nothing more.
        let stopped = store.control_plane().await.unwrap().stopped.unwrap();
        assert!(stopped.contains("registration unavailable"), "{stopped}");
        assert!(matches!(
            store.register(CommandId::new(), &first).await,
            Err(StoreError::ControlPlaneStopped { .. })
        ));
        store.close().await.unwrap();
    }
}
