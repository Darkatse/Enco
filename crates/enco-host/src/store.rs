//! Enco's store, the one implementation of the kernel's persistence port: a SQLite database, with
//! content-addressed files beside it for blobs and components.
mod accept;
mod blob;
mod commit;
mod connections;
mod consensus;
mod content;
mod control;
mod database;
mod evidence;
mod log;
mod plans;
mod registry;
mod roots;
mod rows;
mod schedules;
mod sessions;

use crate::sqlite::Ordered;
use async_trait::async_trait;
pub use blob::blob_path;
use consensus::Consensus;
use database::Database;
use enco_core::*;
use enco_kernel::*;
use enco_space::{Command, CommandBody, Root};
use rusqlite::Connection;
use std::path::PathBuf;

/// Files owned by the persistence adapter.
pub struct StorePaths {
    /// SQLite authority.
    pub db: PathBuf,
    /// Content-addressed files the Agent and the owner read by path; removable history.
    pub blobs: PathBuf,
    /// Retained content-addressed components.
    pub artifacts: PathBuf,
}

/// Enco's store: the SQLite database, with the content files and node identity that go with it.
///
/// It also runs this node's voter in the Space's control plane, whose log and records live in
/// the same database.
pub struct SqliteStore {
    database: Ordered<Database>,
    consensus: Consensus,
    paths: StorePaths,
    node: NodeId,
    /// Where a root created on this node works until the owner changes it.
    default_working_dir: WorkingDir,
}

impl SqliteStore {
    /// Open the authority and start this node's voter in the control plane, initializing the
    /// schema, the node identity and the Space on first use.
    ///
    /// A root created through this store starts in `workspace` on this node. Fails when
    /// another store has the database open, or when the database has another schema version, or
    /// its Space another version, than this host speaks.
    pub async fn open(paths: StorePaths, workspace: PathBuf) -> Result<Self, StoreError> {
        if let Some(parent) = paths.db.parent() {
            tokio::fs::create_dir_all(parent).await.map_err(backend)?;
        }
        tokio::fs::create_dir_all(&paths.blobs)
            .await
            .map_err(backend)?;
        tokio::fs::create_dir_all(&paths.artifacts)
            .await
            .map_err(backend)?;
        let db = paths.db.clone();
        let (database, node) = tokio::task::spawn_blocking(move || database::open(&db))
            .await
            .map_err(backend)??;
        let default_working_dir = WorkingDir::new(node, workspace).map_err(backend)?;
        let database = Ordered::new(database);
        Ok(Self {
            consensus: Consensus::start(&database, node).await?,
            database,
            paths,
            node,
            default_working_dir,
        })
    }

    /// Stop this node's voter, and wait until every task of it has ended and let go of the
    /// database.
    ///
    /// Call it last, once everything that writes to the store has stopped. The database can be
    /// opened again as soon as this store is then dropped. Fails when the voter had panicked.
    pub async fn close(&self) -> Result<(), StoreError> {
        self.consensus.stop().await
    }

    fn artifact_path(&self, hash: &ContentHash) -> PathBuf {
        self.paths.artifacts.join(format!("{hash}.wasm"))
    }

    /// Run `read` in one read transaction, so the statements of one answer see one state.
    async fn read<T: Send + 'static>(
        &self,
        read: impl FnOnce(&Connection) -> Result<T, StoreError> + Send + 'static,
    ) -> Result<T, StoreError> {
        self.run(move |connection| {
            let tx = connection.transaction().map_err(backend)?;
            read(&tx)
        })
        .await
    }

    pub(crate) async fn run<T: Send + 'static>(
        &self,
        operation: impl FnOnce(&mut Connection) -> Result<T, StoreError> + Send + 'static,
    ) -> Result<T, StoreError> {
        self.database
            .run(move |database| operation(&mut database.connection))
            .await
            .map_err(backend)?
    }
}

fn backend(e: impl std::fmt::Display) -> StoreError {
    StoreError::Backend(e.to_string())
}

fn encode(value: &impl serde::Serialize) -> Result<String, StoreError> {
    serde_json::to_string(value).map_err(backend)
}

#[async_trait]
impl Store for SqliteStore {
    async fn node(&self) -> Result<NodeRecord, StoreError> {
        let id = self.node;
        self.run(move |connection| {
            let value: String = connection
                .query_row("SELECT value FROM meta WHERE key='safe_mode'", [], |r| {
                    r.get(0)
                })
                .map_err(backend)?;
            Ok(NodeRecord {
                id,
                safe_mode: match value.as_str() {
                    "0" => false,
                    "1" => true,
                    _ => return Err(backend("invalid safe_mode value")),
                },
            })
        })
        .await
    }

    async fn set_safe_mode(&self, enabled: bool) -> Result<(), StoreError> {
        self.run(move |connection| {
            connection
                .execute(
                    "UPDATE meta SET value=? WHERE key='safe_mode'",
                    [if enabled { "1" } else { "0" }],
                )
                .map_err(backend)?;
            Ok(())
        })
        .await
    }

    async fn sessions(&self) -> Result<Vec<SessionRecord>, StoreError> {
        self.read(sessions::all).await
    }

    async fn session_by_name(&self, name: &str) -> Result<Option<SessionRecord>, StoreError> {
        let name = name.to_owned();
        self.read(move |connection| sessions::named(connection, &name))
            .await
    }

    async fn children(&self, parent: SessionId) -> Result<Vec<SessionRecord>, StoreError> {
        self.read(move |connection| sessions::children(connection, parent))
            .await
    }

    async fn session(&self, id: SessionId) -> Result<Option<SessionRecord>, StoreError> {
        self.read(move |connection| sessions::get(connection, id))
            .await
    }

    async fn committed_session(&self, id: SessionId) -> Result<Option<SessionRecord>, StoreError> {
        self.run(move |connection| sessions::committed(connection, id))
            .await
    }

    async fn committed_lineage(
        &self,
        id: SessionId,
    ) -> Result<(SessionRecord, Vec<SessionRecord>), StoreError> {
        self.read(move |connection| sessions::lineage(connection, id))
            .await
    }

    async fn unarchived_views(&self) -> Result<Vec<SessionViews>, StoreError> {
        self.read(sessions::views).await
    }

    async fn create_root(
        &self,
        command: CommandId,
        root: NewRoot,
        if_taken: IfTaken,
    ) -> Result<GivenRoot, StoreError> {
        let root = Root::try_from(Creation {
            id: root.id,
            name: root.name,
            parent: None,
            created_at: root.created_at,
            node: self.node,
            profile: root.profile,
            working_dir: self.default_working_dir.clone(),
        })
        .map_err(backend)?;
        let body = CommandBody::CreateRoot { root, if_taken };
        self.consensus.submit(Command { id: command, body }).await?;
        self.read(move |connection| roots::given(connection, command))
            .await
    }

    async fn archive_root(
        &self,
        command: CommandId,
        root: SessionId,
        at: DateTime<Utc>,
    ) -> Result<Vec<SessionRef>, StoreError> {
        let body = CommandBody::ArchiveRoot { root, at };
        self.consensus.submit(Command { id: command, body }).await?;
        self.read(move |connection| roots::taken(connection, command, root))
            .await
    }

    async fn log(
        &self,
        session: SessionId,
        after: Option<LogPos>,
    ) -> Result<Vec<Entry>, StoreError> {
        self.run(move |connection| log::log(connection, session, after))
            .await
    }

    async fn halt_subtree(
        &self,
        top: SessionId,
        source: EventSource,
        halt: Halt,
        at: DateTime<Utc>,
    ) -> Result<Vec<SessionRef>, StoreError> {
        self.run(move |connection| sessions::halt_subtree(connection, top, &source, &halt, at))
            .await
    }

    async fn archive_child(
        &self,
        child: SessionId,
        source: EventSource,
        halt: Halt,
        at: DateTime<Utc>,
    ) -> Result<Vec<SessionRef>, StoreError> {
        self.run(move |connection| sessions::archive_child(connection, child, &source, &halt, at))
            .await
    }

    async fn log_before(
        &self,
        session: SessionId,
        before: Option<LogPos>,
        limit: usize,
    ) -> Result<Vec<Entry>, StoreError> {
        self.run(move |connection| log::log_before(connection, session, before, limit))
            .await
    }

    async fn log_entry(
        &self,
        session: SessionId,
        pos: LogPos,
    ) -> Result<Option<Entry>, StoreError> {
        self.run(move |connection| log::log_entry(connection, session, pos))
            .await
    }

    async fn child_state(&self, child: SessionId) -> Result<ChildState, StoreError> {
        self.read(move |connection| sessions::child_state(connection, child))
            .await
    }

    async fn commit(
        &self,
        session: SessionId,
        commit: Commit,
    ) -> Result<CommitOutcome, StoreError> {
        let plan = match &commit.plan {
            Some(plan) => self.prepare_plan(session, plan.clone()).await?,
            None => None,
        };
        let node = self.node;
        self.run(move |connection| commit::commit(connection, node, session, commit, plan))
            .await
    }

    async fn plan(&self, hash: &ContentHash) -> Result<ContextPlan, StoreError> {
        let hash = *hash;
        let encoded = self
            .run(move |connection| plans::read(connection, hash))
            .await?;
        tokio::task::spawn_blocking(move || plans::restore(encoded))
            .await
            .map_err(backend)?
    }

    async fn consumed_message(
        &self,
        protocol: &str,
        account: &str,
        conversation: &str,
        message: &str,
    ) -> Result<Option<ConsumedMessage>, StoreError> {
        let [protocol, account, conversation, message] =
            [protocol, account, conversation, message].map(str::to_owned);
        self.run(move |connection| {
            log::consumed_message(connection, &protocol, &account, &conversation, &message)
        })
        .await
    }

    async fn accept(
        &self,
        events: &[Event],
        connection: Option<&ConnectionWrite>,
    ) -> Result<Vec<Accepted>, StoreError> {
        let events = events.to_vec();
        let write = connection.cloned();
        self.run(move |connection| accept::accept(connection, &events, write.as_ref()))
            .await
    }

    async fn connection_update_seen(&self, key: &str, update: &str) -> Result<bool, StoreError> {
        let (key, update) = (key.to_owned(), update.to_owned());
        self.run(move |connection| connections::update_seen(connection, &key, &update))
            .await
    }

    async fn connection(&self, key: &str) -> Result<Option<serde_json::Value>, StoreError> {
        let key = key.to_owned();
        self.run(move |connection| connections::state(connection, &key))
            .await
    }

    async fn delivery_failures(&self, key: &str) -> Result<Vec<DeliverySettlement>, StoreError> {
        let key = key.to_owned();
        self.run(move |connection| connections::recent_failures(connection, &key))
            .await
    }

    async fn delivered_message(
        &self,
        key: &str,
        target: &str,
        message: &str,
    ) -> Result<Option<Delivery>, StoreError> {
        let [key, target, message] = [key, target, message].map(str::to_owned);
        self.run(move |connection| connections::delivered(connection, &key, &target, &message))
            .await
    }

    async fn pending(&self, session: SessionId) -> Result<Vec<Event>, StoreError> {
        self.run(move |connection| sessions::pending(connection, session))
            .await
    }

    async fn schedules(&self, session: Option<SessionId>) -> Result<Vec<Schedule>, StoreError> {
        self.read(move |connection| schedules::list(connection, session))
            .await
    }

    async fn registry(&self) -> Result<RegistryState, StoreError> {
        self.read(registry::read).await
    }

    async fn register(
        &self,
        command: CommandId,
        registration: &Registration,
    ) -> Result<RegistrationDecision, StoreError> {
        let body = CommandBody::Register(registration.clone());
        self.consensus.submit(Command { id: command, body }).await?;
        self.read(move |connection| {
            registry::offered(command, control::decision(connection, command)?)
        })
        .await
    }

    async fn registration_decision(
        &self,
        command: CommandId,
    ) -> Result<Option<RegistrationDecision>, StoreError> {
        self.read(move |connection| {
            control::decided(connection, command)?
                .map(|decision| registry::offered(command, decision))
                .transpose()
        })
        .await
    }

    async fn unfollowed(&self) -> Result<Vec<Registration>, StoreError> {
        self.read(registry::unfollowed).await
    }

    async fn follow(&self, write: &FollowWrite) -> Result<(), StoreError> {
        let write = write.clone();
        self.run(move |connection| registry::follow(connection, &write))
            .await
    }

    async fn promote(&self, generation: GenerationId) -> Result<(), StoreError> {
        self.run(move |connection| registry::promote(connection, generation))
            .await
    }

    async fn activate(&self, change: &ActivationWrite) -> Result<(), StoreError> {
        let change = change.clone();
        self.run(move |connection| registry::activate(connection, &change))
            .await
    }

    async fn retain_artifacts(
        &self,
        hashes: &std::collections::HashSet<ContentHash>,
    ) -> Result<(), StoreError> {
        let retained: std::collections::BTreeSet<_> =
            hashes.iter().map(|hash| format!("{hash}.wasm")).collect();
        let mut files = tokio::fs::read_dir(&self.paths.artifacts)
            .await
            .map_err(backend)?;
        while let Some(file) = files.next_entry().await.map_err(backend)? {
            if !file
                .file_name()
                .to_str()
                .is_some_and(|name| retained.contains(name))
            {
                tokio::fs::remove_file(file.path()).await.map_err(backend)?;
            }
        }
        Ok(())
    }

    async fn put_blob(&self, bytes: &[u8]) -> Result<ContentHash, StoreError> {
        let hash = ContentHash::of(bytes);
        content::put(&self.blob_path(&hash), bytes).await?;
        Ok(hash)
    }

    async fn get_blob(&self, hash: &ContentHash) -> Result<Vec<u8>, StoreError> {
        content::get(&self.blob_path(hash), hash, StoreError::Blob).await
    }

    async fn put_artifact(&self, bytes: &[u8]) -> Result<ContentHash, StoreError> {
        let hash = ContentHash::of(bytes);
        content::put(&self.artifact_path(&hash), bytes).await?;
        Ok(hash)
    }

    async fn artifact(&self, hash: &ContentHash) -> Result<Vec<u8>, StoreError> {
        content::get(&self.artifact_path(hash), hash, StoreError::Artifact).await
    }

    fn blob_path(&self, hash: &ContentHash) -> PathBuf {
        blob_path(&self.paths.blobs, hash)
    }

    async fn put_evidence(&self, bytes: &[u8]) -> Result<ContentHash, StoreError> {
        let bytes = bytes.to_vec();
        self.run(move |connection| evidence::put(connection, &bytes))
            .await
    }

    async fn evidence(&self, hash: &ContentHash) -> Result<Vec<u8>, StoreError> {
        let hash = *hash;
        self.run(move |connection| evidence::get(connection, hash))
            .await
    }
}

fn signed(value: u64) -> Result<i64, StoreError> {
    i64::try_from(value).map_err(backend)
}
