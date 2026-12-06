//! The voter's storage against openraft's own checks, and what a snapshot carries.
use super::{log::Log, machine::Machine, *};
use crate::store::{self, roots, sessions};
use enco_core::*;
use enco_kernel::GivenRoot;
use enco_space::{CommandBody, Root};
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
        let (dir, database, node) = fresh();
        let (storage, _) = Storage::over(database);
        Ok((dir, Log::new(storage.clone()), Machine::new(storage, node)))
    }
}

// The checks wait a second after each purge, for stores that purge in the background.
#[tokio::test(start_paused = true)]
async fn the_voters_storage_passes_openrafts_checks() {
    Suite::test_all(Fresh).await.unwrap();
}

/// The control plane of `database` as it is now, with the position it reflects.
async fn snapshot(
    database: &Ordered<Database>,
    node: NodeId,
) -> SnapshotOf<TypeConfig, control::Snapshot> {
    Machine::new(Storage::over(database.clone()).0, node)
        .build_snapshot()
        .await
        .unwrap()
}

/// Every Session row of `database` in identity order, each with the inputs waiting for it.
async fn rows(database: &Ordered<Database>) -> Vec<(SessionRecord, Vec<Event>)> {
    let read = |database: &mut Database| {
        let mut rows = sessions::all(&database.connection)?;
        rows.sort_by_key(|row| row.id);
        rows.into_iter()
            .map(|row| {
                let pending = sessions::pending(&database.connection, row.id)?;
                Ok((row, pending))
            })
            .collect::<Result<_, StoreError>>()
    };
    database.run(read).await.unwrap().unwrap()
}

/// A command that gives `name` a new root created to run on `node`.
fn create(name: &str, node: NodeId) -> (SessionId, Command) {
    let id = SessionId::new();
    let root = Root::try_from(Creation {
        id,
        name: name.parse().unwrap(),
        parent: None,
        created_at: Utc::now(),
        node,
        profile: ProfileName::default(),
        working_dir: WorkingDir::new(node, "/work".into()).unwrap(),
    })
    .unwrap();
    let body = CommandBody::CreateRoot {
        root,
        if_taken: IfTaken::Suffix,
    };
    let command = Command {
        id: CommandId::new(),
        body,
    };
    (id, command)
}

/// Give the root `parent` a child row, as the commit of a delegation does.
async fn delegate(database: &Ordered<Database>, child: Creation) {
    let write = move |database: &mut Database| {
        let tx = database.connection.transaction().map_err(backend)?;
        sessions::create_child(&tx, &child)?;
        tx.commit().map_err(backend)
    };
    database.run(write).await.unwrap().unwrap();
}

#[tokio::test]
async fn a_node_that_installs_snapshots_has_the_rows_of_one_that_applied_the_log() {
    let (_applied_dir, applied, node) = fresh();
    let consensus = Consensus::start(&applied, node).await.unwrap();
    let (old, command) = create("work", node);
    consensus.submit(command).await.unwrap();
    let name: SessionName = "work".parse().unwrap();
    let child = Creation {
        id: SessionId::new(),
        name: name.child("research").unwrap(),
        parent: Some(SessionRef { id: old, name }),
        created_at: Utc::now(),
        node,
        profile: ProfileName::default(),
        working_dir: WorkingDir::new(node, "/work".into()).unwrap(),
    };
    delegate(&applied, child.clone()).await;
    let (earlier, earlier_rows) = (snapshot(&applied, node).await, rows(&applied).await);
    // The archive takes the child with the root, and frees the name for the root listed next.
    let archive = CommandBody::ArchiveRoot {
        root: old,
        at: Utc::now(),
    };
    for body in [archive, create("work", node).1.body] {
        let id = CommandId::new();
        consensus.submit(Command { id, body }).await.unwrap();
    }
    consensus.stop().await.unwrap();
    let (later, later_rows) = (snapshot(&applied, node).await, rows(&applied).await);
    assert_eq!(later_rows.len(), 3);

    // The same node, behind: it never sees the commands, only the two states.
    let (_behind_dir, behind, _) = fresh();
    let mut machine = Machine::new(Storage::over(behind.clone()).0, node);
    machine
        .install_snapshot(&earlier.meta, earlier.snapshot)
        .await
        .unwrap();
    delegate(&behind, child).await;
    assert_eq!(rows(&behind).await, earlier_rows);
    machine
        .install_snapshot(&later.meta, later.snapshot.clone())
        .await
        .unwrap();
    assert_eq!(rows(&behind).await, later_rows);
    let installed = machine.build_snapshot().await.unwrap();
    assert_eq!(installed.meta, later.meta);
    assert_eq!(installed.snapshot, later.snapshot);
}

#[tokio::test]
async fn a_request_reads_its_archived_root_on_a_node_that_never_gave_it_a_row() {
    let (_applied_dir, applied, node) = fresh();
    let consensus = Consensus::start(&applied, node).await.unwrap();
    let (root, create) = create("work", node);
    let request = create.id;
    let archive = Command {
        id: CommandId::new(),
        body: CommandBody::ArchiveRoot {
            root,
            at: Utc::now(),
        },
    };
    for command in [create, archive] {
        consensus.submit(command).await.unwrap();
    }
    consensus.stop().await.unwrap();
    let taken = snapshot(&applied, node).await;

    // The node meets the root already archived, so the root gets no row there.
    let (_late_dir, late, _) = fresh();
    Machine::new(Storage::over(late.clone()).0, node)
        .install_snapshot(&taken.meta, taken.snapshot)
        .await
        .unwrap();
    assert!(rows(&late).await.is_empty());
    let read = move |database: &mut Database| roots::given(&database.connection, request);
    let given = late.run(read).await.unwrap().unwrap();
    assert!(matches!(given, GivenRoot::Archived(archived) if archived == root));
}
