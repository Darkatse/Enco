//! Enco's store, the one implementation of the kernel's persistence port: a SQLite database, with
//! content-addressed files beside it for blobs and components.
mod accept;
mod baselines;
mod commit;
mod connections;
mod consensus;
mod content;
mod control;
mod database;
mod error;
mod evidence;
mod exchange;
mod log;
mod lookup;
pub(crate) mod manifest;
mod membership;
mod opening;
mod plans;
mod registry;
mod roots;
mod rows;
mod schedules;
mod secrets;
mod sessions;

use crate::sqlite::Ordered;
use async_trait::async_trait;
pub(crate) use baselines::{BaselineEntry, HomeBaselines};
pub use consensus::KnownNodes;
use consensus::{Consensus, Published};
use content::Contents;
pub use content::{CONTENT_MAX_BYTES, blob_path};
pub use database::CreatedTo;
use database::Database;
use enco_core::*;
use enco_kernel::*;
use enco_space::{CommandBody, MemberRecord, RootRecord};
pub(crate) use error::BackendResult;
pub(in crate::store) use error::FoundedError;
pub use error::OpenStoreError;
use exchange::Exchange;
pub use manifest::{InvalidManifest, InvalidSourcePath, Manifest, SourcePath};
pub(crate) use membership::MemberChange;
pub use membership::{JoinRefused, RelayTaken, StillVotes, TicketRefused};
pub use opening::{Entrant, Join, Joining, Opened, StorePaths};
pub(in crate::store) use rows::{encode, signed};
use rusqlite::Connection;
pub(crate) use secrets::{Outdated, StoredSecrets};
use std::{collections::BTreeMap, path::PathBuf, sync::Arc};
use tokio::sync::watch;

/// Enco's store: the SQLite database, with the content files and the node's membership that go
/// with it.
///
/// It also runs this node's replica of the Space's control plane, whose log and records live in
/// the same database.
pub struct SqliteStore {
    database: Ordered<Database>,
    consensus: Consensus,
    /// What talks with the other members: content this node lacks is fetched through it.
    exchange: Arc<Exchange>,
    published: Published,
    contents: Arc<Contents>,
    /// This node's record in the Space, as it was when the store opened; a node keeps its name.
    member: Member,
    /// What this store's database was created to do: found a Space or join one.
    created_to: CreatedTo,
    /// Where a root created on this node works until the owner changes it.
    default_working_dir: WorkingDir,
}

impl SqliteStore {
    /// This node's member record, as it was when the store opened.
    pub fn member(&self) -> &Member {
        &self.member
    }

    /// What this store's database was created to do: found a Space or join one.
    pub fn created_to(&self) -> CreatedTo {
        self.created_to
    }

    /// Wait until this node knows that it was removed from its Space.
    ///
    /// It learns so from its own log, or from a member that says so over the link. Its store is
    /// then not opened again: every later try fails with [`OpenStoreError::Removed`].
    pub async fn removed(&self) {
        self.published.removed().cancelled().await;
    }

    /// Stop this node's replica, and wait until every task of it has ended and let go of the
    /// database.
    ///
    /// Call it last, once everything that writes to the store has stopped. The database can be
    /// opened again as soon as this store is then dropped. Fails when the replica, or an answer
    /// to another member, had panicked.
    pub async fn close(&self) -> Result<(), StoreError> {
        self.consensus.stop().await
    }

    /// Run `read` in one read transaction, so the statements of one answer see one state.
    async fn read<T: Send + 'static>(
        &self,
        read: impl FnOnce(&Connection) -> Result<T, StoreError> + Send + 'static,
    ) -> Result<T, StoreError> {
        self.run(move |connection| {
            let tx = connection.transaction().backend()?;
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
            .backend()?
    }
}

#[async_trait]
impl Store for SqliteStore {
    async fn control_plane(&self) -> Result<ControlPlane, StoreError> {
        self.read(consensus::status).await
    }

    fn applied(&self) -> watch::Receiver<Option<u64>> {
        self.published.applied()
    }

    fn node(&self) -> NodeRef {
        NodeRef {
            id: self.member.node,
            name: self.member.name.clone(),
        }
    }

    async fn safe_mode(&self) -> Result<bool, StoreError> {
        self.run(|connection| database::safe_mode(connection)).await
    }

    async fn set_safe_mode(&self, enabled: bool) -> Result<(), StoreError> {
        self.run(move |connection| database::set_safe_mode(connection, enabled))
            .await
    }

    async fn sessions(&self) -> Result<Vec<Located<SessionRecord>>, StoreError> {
        let node = self.member.node;
        self.read(move |connection| lookup::all(connection, node))
            .await
    }

    async fn look_up(
        &self,
        selector: &SessionSelector,
    ) -> Result<Result<Located<SessionRecord>, SessionLookupError>, StoreError> {
        let (node, selector) = (self.member.node, selector.clone());
        self.read(move |connection| lookup::look_up(connection, node, &selector))
            .await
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

    async fn profiles_in_use(&self) -> Result<BTreeMap<ProfileName, Vec<SessionName>>, StoreError> {
        self.read(sessions::profiles_in_use).await
    }

    async fn create_root(
        &self,
        command: CommandId,
        root: NewRoot,
        if_taken: IfTaken,
    ) -> Result<SessionId, SubmitError> {
        let root = roots::new_root(root, self.member.node, self.default_working_dir.clone())?;
        let body = CommandBody::CreateRoot { root, if_taken };
        self.decide_as(command, body, roots::given).await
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
        by: Option<SessionRef>,
        at: DateTime<Utc>,
    ) -> Result<Result<Vec<SessionRef>, SessionArchived>, StoreError> {
        let node = self.member.node;
        self.run(move |connection| sessions::halt_subtree(connection, node, top, &source, by, at))
            .await
    }

    async fn archive(
        &self,
        top: SessionId,
        by: Option<SessionRef>,
        at: DateTime<Utc>,
    ) -> Result<Result<Vec<SessionRef>, SessionArchived>, SubmitError> {
        let node = self.member.node;
        let root = self.read(move |connection| control::root(connection, top));
        let Some(RootRecord { root, archived_at }) = root.await? else {
            let archive =
                move |connection: &mut _| sessions::archive_child(connection, node, top, by, at);
            return Ok(self.run(archive).await?);
        };
        // An archive is never undone, so what this node knows of one stays true.
        if archived_at.is_some() {
            let archived = self.read(move |connection| roots::archived(connection, &root));
            return Ok(Err(archived.await?));
        }
        let body = CommandBody::ArchiveRoot { root: top, at };
        self.decide(body, move |connection, command| {
            roots::taken(connection, command, node, &root)
        })
        .await
    }

    async fn halt_waits(&self, session: SessionId) -> Result<bool, StoreError> {
        self.read(move |connection| sessions::halt_waits(connection, session))
            .await
    }

    async fn archived_to_halt(&self) -> Result<Vec<SessionId>, StoreError> {
        self.read(sessions::archived_to_halt).await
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
        let node = self.member.node;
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
            .backend()?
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
        let node = self.member.node;
        self.read(move |connection| registry::read(connection, node))
            .await
    }

    async fn register(
        &self,
        command: CommandId,
        registration: &Registration,
    ) -> Result<RegistrationDecision, SubmitError> {
        let body = CommandBody::Register(registration.clone());
        self.decide_as(command, body, |connection, command| {
            control::register_decision(connection, command).map(registry::offered)
        })
        .await
    }

    async fn registration_decision(
        &self,
        command: CommandId,
    ) -> Result<Option<RegistrationDecision>, StoreError> {
        self.read(move |connection| {
            Ok(control::decided_registration(connection, command)?.map(registry::offered))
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

    async fn record_node_registration(
        &self,
        registration: &NodeRegistration,
    ) -> Result<(), StoreError> {
        let (node, registration) = (self.member.node, registration.clone());
        self.run(move |connection| registry::node::record(connection, node, &registration))
            .await
    }

    async fn promote(&self, generation: GenerationCode) -> Result<(), StoreError> {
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
        self.contents.retain_artifacts(&self.database, hashes).await
    }

    async fn fetch_artifact(
        &self,
        hash: &ContentHash,
        wait: FetchWait,
    ) -> Result<Vec<u8>, FetchError> {
        self.exchange
            .fetch(content::Content::artifact(*hash), wait)
            .await
    }

    async fn held_artifact(&self, hash: &ContentHash) -> Result<Option<Vec<u8>>, StoreError> {
        self.contents.read(content::Content::artifact(*hash)).await
    }

    async fn put_blob(&self, bytes: &[u8]) -> Result<ContentHash, StoreError> {
        self.contents.put(ContentKind::Blob, bytes).await
    }

    async fn fetch_blob(&self, hash: &ContentHash, wait: FetchWait) -> Result<Vec<u8>, FetchError> {
        self.exchange
            .fetch(content::Content::blob(*hash), wait)
            .await
    }

    async fn held_blob(&self, hash: &ContentHash) -> Result<Option<Vec<u8>>, StoreError> {
        self.contents.read(content::Content::blob(*hash)).await
    }

    async fn get_blob(&self, hash: &ContentHash) -> Result<Vec<u8>, StoreError> {
        self.contents.get(content::Content::blob(*hash)).await
    }

    async fn put_artifact(&self, bytes: &[u8]) -> Result<ContentHash, StoreError> {
        self.contents.put(ContentKind::Artifact, bytes).await
    }

    async fn artifact(&self, hash: &ContentHash) -> Result<Vec<u8>, StoreError> {
        self.contents.get(content::Content::artifact(*hash)).await
    }

    fn blob_path(&self, hash: &ContentHash) -> PathBuf {
        self.contents.blob_path(hash)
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
