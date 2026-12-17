//! The voter's storage against openraft's own checks, its state machine against a model, and
//! three voters on a network that fails.
mod faults;
mod model;
mod reference;
mod script;

use super::{log::Log, machine::Machine, *};
use crate::{
    link::Unlinked,
    store::{self, roots, sessions},
};
use enco_core::*;
use enco_kernel::GivenRoot;
use enco_space::{CommandBody, Root};
use openraft::{
    RaftSnapshotBuilder, StorageError,
    storage::RaftStateMachine,
    testing::log::{StoreBuilder, Suite},
    type_config::alias::SnapshotOf,
};
use tempfile::TempDir;

/// openraft's checks number the members of the groups they build.
impl From<u64> for Voter {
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

/// The state machine of `node` over `database`, with what it publishes read from there.
async fn machine(database: &Ordered<Database>, node: NodeId) -> Machine {
    Machine::new(
        Storage::over(database.clone()).0,
        node,
        published(database).await,
    )
}

/// What `database` holds now, as its store would publish it.
async fn published(database: &Ordered<Database>) -> Published {
    let read = |database: &mut Database| Published::read(&mut database.connection);
    database.run(read).await.unwrap().unwrap()
}

/// The record `node` founds a Space with: named `mac`, it declares no address, and its keys are
/// text the store does not read.
fn founder(node: NodeId) -> Member {
    Member {
        node,
        name: "mac".parse().unwrap(),
        sealing_key: SealingKey::new("key of mac".into()),
        identity_key: IdentityKey::new("identity key of mac".into()),
        endpoint: EndpointId::new("endpoint of mac".into()),
        addresses: Default::default(),
    }
}

struct Fresh;

impl StoreBuilder<TypeConfig, Log, Machine, TempDir> for Fresh {
    async fn build(&self) -> Result<(TempDir, Log, Machine), StorageError<TypeConfig>> {
        let (dir, database, node) = fresh();
        let (storage, _) = Storage::over(database.clone());
        let machine = machine(&database, node).await;
        Ok((dir, Log::new(storage), machine))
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
    let mut machine = machine(database, node).await;
    machine.build_snapshot().await.unwrap()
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

#[tokio::test]
async fn a_request_reads_its_archived_root_on_a_node_that_never_gave_it_a_row() {
    let (_applied_dir, applied, node) = fresh();
    let consensus = Consensus::start(
        &applied,
        node,
        CreatedTo::Found,
        Arc::new(Unlinked),
        published(&applied).await,
    )
    .await
    .unwrap();
    consensus
        .submit(Command::found(founder(node)))
        .await
        .unwrap();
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
    let mut machine = machine(&late, node).await;
    machine
        .install_snapshot(&taken.meta, taken.snapshot)
        .await
        .unwrap();
    assert!(rows(&late).await.is_empty());
    let read = move |database: &mut Database| roots::given(&database.connection, request);
    let given = late.run(read).await.unwrap().unwrap();
    assert!(matches!(given, GivenRoot::Archived(archived) if archived == root));
}
