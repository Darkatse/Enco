//! The kernel's persistence port, answered from this node's database and content files.
//!
//! It holds no rule of its own: each call goes to the module that owns the rows or files it is
//! about.
use super::{
    FullNodeStore, TreeProfiles, accept, commit, connections, consensus, content::Content,
    database, evidence, heard, holder, log, lookup, plans, registry, roots, schedules, sessions,
    subtree,
};
use async_trait::async_trait;
use enco_core::*;
use enco_kernel::*;
use enco_space::CommandBody;
use std::{collections::BTreeMap, path::PathBuf, sync::Arc};
use tokio::sync::watch;

#[async_trait]
impl Store for FullNodeStore {
    async fn control_plane(&self) -> Result<ControlPlane, StoreError> {
        self.database.read(consensus::status).await
    }

    fn applied(&self) -> watch::Receiver<Option<u64>> {
        self.space.published.applied()
    }

    fn contact(&self) -> watch::Receiver<Contact> {
        self.space.contact()
    }

    async fn absences_heard_of(
        &self,
        main: Option<SessionId>,
    ) -> Result<Vec<(SessionRecord, AbsenceId)>, StoreError> {
        let node = self.space.member.node;
        self.database
            .read(move |connection| heard::absences(connection, node, main))
            .await
    }

    async fn until_in_contact(&self) -> Result<(), StoreError> {
        self.space.until_in_contact().await
    }

    fn node(&self) -> NodeRef {
        NodeRef {
            id: self.space.member.node,
            name: self.space.member.name.clone(),
        }
    }

    fn log_changes(&self) -> SessionChanges {
        SessionChanges::of(&self.change_senders.log)
    }

    fn inbox_changes(&self) -> SessionChanges {
        SessionChanges::of(&self.change_senders.inbox)
    }

    fn tree_changes(&self) -> SessionChanges {
        SessionChanges::of(&self.change_senders.tree)
    }

    async fn safe_mode(&self) -> Result<bool, StoreError> {
        self.database.read(database::safe_mode).await
    }

    async fn set_safe_mode(&self, enabled: bool) -> Result<(), StoreError> {
        self.database
            .write(move |database| database::set_safe_mode(&database.connection, enabled))
            .await
    }

    async fn sessions(&self) -> Result<Vec<KnownSession>, StoreError> {
        let (node, troubles) = (self.space.member.node, self.troubles());
        self.database
            .read(move |connection| lookup::all(connection, node, &troubles))
            .await
    }

    async fn elsewhere(&self, id: SessionId) -> Result<Option<Elsewhere>, StoreError> {
        let (node, troubles) = (self.space.member.node, self.troubles());
        self.database
            .read(move |connection| lookup::elsewhere(connection, node, id, &troubles))
            .await
    }

    async fn look_up(
        &self,
        selector: &SessionSelector,
    ) -> Result<Result<SessionRecord, SessionLookupError>, StoreError> {
        let selector = selector.clone();
        self.database
            .read(move |connection| lookup::look_up(connection, &selector))
            .await
    }

    async fn session_by_name(&self, name: &str) -> Result<Option<SessionRecord>, StoreError> {
        let name = name.to_owned();
        self.database
            .read(move |connection| sessions::named(connection, &name))
            .await
    }

    async fn children(&self, parent: SessionId) -> Result<Vec<SessionRecord>, StoreError> {
        self.database
            .read(move |connection| sessions::children(connection, parent))
            .await
    }

    async fn session(&self, id: SessionId) -> Result<Option<SessionRecord>, StoreError> {
        self.database
            .read(move |connection| sessions::get(connection, id))
            .await
    }

    async fn committed_session(&self, id: SessionId) -> Result<Option<SessionRecord>, StoreError> {
        self.database
            .read(move |connection| sessions::committed(connection, id))
            .await
    }

    async fn committed_lineage(
        &self,
        id: SessionId,
    ) -> Result<(SessionRecord, Vec<SessionRecord>), StoreError> {
        self.database
            .read(move |connection| sessions::lineage(connection, id))
            .await
    }

    async fn profiles_in_use(&self) -> Result<BTreeMap<ProfileName, Vec<SessionName>>, StoreError> {
        self.database.read(sessions::profiles_in_use).await
    }

    async fn profiles_in_tree(
        &self,
        root: SessionId,
    ) -> Result<BTreeMap<ProfileName, SessionName>, StoreError> {
        self.database
            .read(move |connection| sessions::profiles_in_tree(connection, root))
            .await
    }

    async fn create_root(
        &self,
        command: CommandId,
        root: NewRoot,
        if_taken: IfTaken,
    ) -> Result<SessionId, SubmitError> {
        let root = roots::new_root(
            root,
            self.space.member.node,
            self.default_working_dir.clone(),
        )?;
        let body = CommandBody::CreateRoot { root, if_taken };
        self.space.decide_as(command, body, roots::given).await
    }

    fn default_working_dir(&self) -> WorkingDir {
        self.default_working_dir.clone()
    }

    async fn arrival(&self, session: SessionId) -> Result<Option<Arrival>, StoreError> {
        self.database
            .read(move |connection| holder::arrival(connection, session))
            .await
    }

    async fn roam_obstacle(
        &self,
        root: SessionId,
        to: NodeId,
    ) -> Result<Option<RoamObstacle>, StoreError> {
        let profiles = TreeProfiles::Told(self.profiles_in_tree(root).await?);
        holder::obstacle(self, root, to, profiles).await
    }

    async fn prepare_holder(
        &self,
        root: SessionId,
        to: NodeId,
    ) -> Result<Option<RoamFailure>, StoreError> {
        holder::prepare_holder(self, root, to).await
    }

    async fn change_holder(
        &self,
        command: CommandId,
        root: SessionId,
        held: Epoch,
        to: NodeId,
        cause: HolderChangeCause,
    ) -> Result<HolderChangeOutcome, StoreError> {
        holder::change_holder(self, command, root, held, to, cause).await
    }

    async fn withdraw_holder_change(
        &self,
        command: CommandId,
    ) -> Result<HolderChangeOutcome, StoreError> {
        holder::withdraw(self, command).await
    }

    async fn prepare_takeover(&self, root: SessionId) -> Result<BeforeTakeover, StoreError> {
        holder::prepare_takeover(self, root).await
    }

    async fn take_over(
        &self,
        root: SessionId,
        held: Epoch,
        by: TakeoverBy,
    ) -> Result<Result<(), SessionArchived>, SubmitError> {
        holder::take_over(self, root, held, by).await
    }

    async fn log(
        &self,
        session: SessionId,
        after: Option<LogPos>,
    ) -> Result<Vec<Entry>, StoreError> {
        self.database
            .read(move |connection| log::log(connection, session, after))
            .await
    }

    async fn archive(
        &self,
        top: SessionId,
        by: Option<SessionRef>,
        at: DateTime<Utc>,
    ) -> Result<Result<(), SessionArchived>, SubmitError> {
        self.archive_subtree(top, by, at).await
    }

    async fn halted(&self, top: SessionId, halt: EventId) -> Result<Vec<SessionRef>, StoreError> {
        self.database
            .read(move |connection| subtree::halted(connection, top, halt))
            .await
    }

    async fn halt_waits(&self, session: SessionId) -> Result<bool, StoreError> {
        self.database
            .read(move |connection| subtree::halt_waits(connection, session))
            .await
    }

    async fn log_before(
        &self,
        session: SessionId,
        before: Option<LogPos>,
        limit: usize,
    ) -> Result<Vec<Entry>, StoreError> {
        self.database
            .read(move |connection| log::log_before(connection, session, before, limit))
            .await
    }

    async fn child_state(&self, child: SessionId) -> Result<ChildState, StoreError> {
        self.database
            .read(move |connection| sessions::child_state(connection, child))
            .await
    }

    async fn commit(
        &self,
        session: SessionId,
        commit: Arc<Commit>,
    ) -> Result<CommitOutcome, StoreError> {
        let plan = match &commit.plan {
            Some(plan) => plans::prepare(&self.database, session, plan.clone()).await?,
            None => None,
        };
        let lease = Arc::clone(&self.space.lease);
        self.database
            .write(move |database| commit::commit(database, &lease, session, &commit, plan))
            .await
    }

    async fn plan(&self, hash: &ContentHash) -> Result<ContextPlan, StoreError> {
        plans::recorded(&self.database, *hash).await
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
        self.database
            .read(move |connection| {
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
        self.database
            .write(move |database| accept::accept(database, &events, write.as_ref()))
            .await
    }

    async fn connection_update_seen(&self, key: &str, update: &str) -> Result<bool, StoreError> {
        let (key, update) = (key.to_owned(), update.to_owned());
        self.database
            .read(move |connection| connections::update_seen(connection, &key, &update))
            .await
    }

    async fn connection(&self, key: &str) -> Result<Option<serde_json::Value>, StoreError> {
        let key = key.to_owned();
        self.database
            .read(move |connection| connections::state(connection, &key))
            .await
    }

    async fn delivery_failures(&self, key: &str) -> Result<Vec<DeliverySettlement>, StoreError> {
        let key = key.to_owned();
        self.database
            .read(move |connection| connections::recent_failures(connection, &key))
            .await
    }

    async fn delivered_message(
        &self,
        key: &str,
        target: &str,
        message: &str,
    ) -> Result<Option<Delivery>, StoreError> {
        let [key, target, message] = [key, target, message].map(str::to_owned);
        self.database
            .read(move |connection| connections::delivered(connection, &key, &target, &message))
            .await
    }

    async fn pending(&self, session: SessionId) -> Result<Vec<Event>, StoreError> {
        self.database
            .read(move |connection| sessions::pending(connection, session))
            .await
    }

    async fn schedules(&self, session: Option<SessionId>) -> Result<Vec<Schedule>, StoreError> {
        self.database
            .read(move |connection| match session {
                Some(session) => schedules::of(connection, session),
                None => schedules::all(connection),
            })
            .await
    }

    async fn schedules_given_here(&self) -> Result<Vec<Schedule>, StoreError> {
        let (node, contact) = (self.space.member.node, self.space.contact());
        self.database
            .read(move |connection| schedules::given_by(connection, node, &contact.borrow()))
            .await
    }

    async fn registry(&self) -> Result<RegistryState, StoreError> {
        let node = self.space.member.node;
        self.database
            .read(move |connection| registry::read(connection, node))
            .await
    }

    async fn register(
        &self,
        command: CommandId,
        registration: &Registration,
    ) -> Result<RegistrationDecision, SubmitError> {
        let body = CommandBody::Register(registration.clone());
        self.space.decide_as(command, body, registry::offered).await
    }

    async fn registration_decision(
        &self,
        command: CommandId,
    ) -> Result<Option<RegistrationDecision>, StoreError> {
        self.space.decided(command, registry::offered).await
    }

    async fn unfollowed(&self) -> Result<Vec<Registration>, StoreError> {
        self.database.read(registry::unfollowed).await
    }

    async fn follow(&self, write: &FollowWrite) -> Result<(), StoreError> {
        let write = write.clone();
        self.database
            .write(move |database| registry::follow(&mut database.connection, &write))
            .await
    }

    async fn record_node_registration(
        &self,
        registration: &NodeRegistration,
    ) -> Result<(), StoreError> {
        let (node, registration) = (self.space.member.node, registration.clone());
        self.database
            .write(move |database| {
                registry::node::record(&mut database.connection, node, &registration)
            })
            .await
    }

    async fn promote(&self, generation: GenerationCode) -> Result<(), StoreError> {
        self.database
            .write(move |database| registry::promote(&database.connection, generation))
            .await
    }

    async fn activate(&self, change: &ActivationWrite) -> Result<(), StoreError> {
        let change = change.clone();
        self.database
            .write(move |database| registry::activate(database, &change))
            .await
    }

    async fn retain_artifacts(
        &self,
        hashes: &std::collections::HashSet<ContentHash>,
    ) -> Result<(), StoreError> {
        self.space
            .contents
            .retain_artifacts(&self.database, hashes)
            .await
    }

    async fn fetch_artifact(
        &self,
        hash: &ContentHash,
        wait: FetchWait,
    ) -> Result<Vec<u8>, FetchError> {
        self.space
            .exchange
            .fetch(Content::artifact(*hash), wait)
            .await
    }

    async fn held_artifact(&self, hash: &ContentHash) -> Result<Option<Vec<u8>>, StoreError> {
        self.space.contents.read(Content::artifact(*hash)).await
    }

    async fn put_blob(&self, bytes: &[u8]) -> Result<ContentHash, StoreError> {
        self.space.contents.put(ContentKind::Blob, bytes).await
    }

    async fn fetch_blob(&self, hash: &ContentHash, wait: FetchWait) -> Result<Vec<u8>, FetchError> {
        self.space.exchange.fetch(Content::blob(*hash), wait).await
    }

    async fn held_blob(&self, hash: &ContentHash) -> Result<Option<Vec<u8>>, StoreError> {
        self.space.contents.read(Content::blob(*hash)).await
    }

    async fn get_blob(&self, hash: &ContentHash) -> Result<Vec<u8>, StoreError> {
        self.space.contents.get(Content::blob(*hash)).await
    }

    async fn put_artifact(&self, bytes: &[u8]) -> Result<ContentHash, StoreError> {
        self.space.contents.put(ContentKind::Artifact, bytes).await
    }

    async fn artifact(&self, hash: &ContentHash) -> Result<Vec<u8>, StoreError> {
        self.space.contents.get(Content::artifact(*hash)).await
    }

    fn blob_path(&self, hash: &ContentHash) -> PathBuf {
        self.space.contents.blob_path(hash)
    }

    async fn put_evidence(&self, bytes: &[u8]) -> Result<ContentHash, StoreError> {
        let bytes = bytes.to_vec();
        self.database
            .write(move |database| evidence::put(&database.connection, &bytes))
            .await
    }

    async fn evidence(&self, hash: &ContentHash) -> Result<Vec<u8>, StoreError> {
        let hash = *hash;
        self.database
            .read(move |connection| evidence::get(connection, hash))
            .await
    }
}
