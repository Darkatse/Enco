//! The voter's storage against openraft's own checks, and what a snapshot carries.
use super::{log::Log, machine::Machine, *};
use crate::store;
use openraft::{
    RaftSnapshotBuilder, StorageError,
    storage::RaftStateMachine,
    testing::log::{StoreBuilder, Suite},
};
use tempfile::TempDir;

/// openraft's checks number the members of the groups they build.
impl From<u64> for Member {
    fn from(number: u64) -> Self {
        Self {
            node: format!("{number:026}").parse().unwrap(),
            joined: 1,
        }
    }
}

/// A database with the store's schema and nothing in it, and the node it belongs to.
fn fresh() -> (TempDir, Ordered<Database>, NodeId) {
    let dir = tempfile::tempdir().unwrap();
    let (database, node) = store::database::open(&dir.path().join("enco.db")).unwrap();
    (dir, Ordered::new(database), node)
}

struct Fresh;

impl StoreBuilder<TypeConfig, Log, Machine, TempDir> for Fresh {
    async fn build(&self) -> Result<(TempDir, Log, Machine), StorageError<TypeConfig>> {
        let (dir, database, _) = fresh();
        let (storage, _) = Storage::over(database);
        Ok((dir, Log::new(storage.clone()), Machine::new(storage)))
    }
}

// The checks wait a second after each purge, for stores that purge in the background.
#[tokio::test(start_paused = true)]
async fn the_voters_storage_passes_openrafts_checks() {
    Suite::test_all(Fresh).await.unwrap();
}

#[tokio::test]
async fn a_snapshot_carries_the_control_plane_to_a_node_that_has_none() {
    let (_founded_dir, founded, node) = fresh();
    Consensus::start(&founded, node)
        .await
        .unwrap()
        .stop()
        .await
        .unwrap();
    let taken = Machine::new(Storage::over(founded).0)
        .build_snapshot()
        .await
        .unwrap();

    let (_empty_dir, empty, _) = fresh();
    let mut machine = Machine::new(Storage::over(empty.clone()).0);
    machine
        .install_snapshot(&taken.meta, taken.snapshot.clone())
        .await
        .unwrap();

    let founded = empty.run(|database| control::founded(&database.connection));
    assert!(founded.await.unwrap().unwrap());
    let installed = machine.build_snapshot().await.unwrap();
    assert_eq!(installed.meta, taken.meta);
    assert_eq!(installed.snapshot, taken.snapshot);
}
