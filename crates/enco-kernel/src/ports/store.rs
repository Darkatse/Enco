use async_trait::async_trait;
use enco_core::*;
use std::{collections::BTreeMap, path::PathBuf, sync::Arc};
use tokio::sync::watch;
mod changes;
mod commit;
mod contact;
mod content;
mod control;
mod error;
mod holder;
mod inbox;
mod lookup;
mod registry;
pub use changes::*;
pub use commit::*;
pub use contact::*;
pub use content::*;
pub use control::*;
pub use error::*;
pub use holder::*;
pub use inbox::*;
pub use lookup::*;
pub use registry::*;

/// Persistence boundary; only the owning actor may commit its state.
#[async_trait]
pub trait Store: Send + Sync {
    // ---- Node state (writer: Kernel)
    /// This node, as it was when the store opened; read without waiting.
    fn node(&self) -> NodeRef;
    /// Whether the next Round uses only the lifeline.
    async fn safe_mode(&self) -> Result<bool, StoreError>;
    /// Kernel-owned update, observed at the next Round boundary.
    async fn set_safe_mode(&self, enabled: bool) -> Result<(), StoreError>;

    // ---- What changed (told once the transaction that changed it has committed)
    /// The Sessions whose Log gets entries from now on.
    fn log_changes(&self) -> SessionChanges;
    /// The Sessions whose Inbox gets an input from now on, whoever wrote it.
    ///
    /// Whoever writes an input does nothing more: the kernel hears of it here and has the
    /// Session's actor look at its Inbox.
    fn inbox_changes(&self) -> SessionChanges;
    /// The trees that get a commit or an input from now on, each by its root, whichever node did
    /// that.
    ///
    /// Whoever goes by what a tree does next, or by its schedules, hears of it here: that follows
    /// from its Logs and Inboxes alone.
    fn tree_changes(&self) -> SessionChanges;

    // ---- Sessions (each row folds its creation record, archive and own Log)
    /// Every Session this node knows, archived ones included, read in one transaction: those it
    /// holds, and its copies of those that other nodes hold.
    async fn sessions(&self) -> Result<Vec<KnownSession>, StoreError>;
    /// Where a Session is, when another node holds it; none when this node does.
    ///
    /// Fails with `UnknownSession` when this node has no such Session.
    async fn elsewhere(&self, id: SessionId) -> Result<Option<Elsewhere>, StoreError>;
    /// Read a Session's effective view: its committed row with its pending commands applied, read
    /// in one transaction.
    ///
    /// Readers outside the Session see it; the Session's actor and Rounds read the committed view.
    async fn session(&self, id: SessionId) -> Result<Option<SessionRecord>, StoreError>;
    /// Read a Session's committed view, the row its own Log and recorded facts give; the actor
    /// reads it after consuming the commands acting on the Session.
    async fn committed_session(&self, id: SessionId) -> Result<Option<SessionRecord>, StoreError>;
    /// Read a Session's committed view and its ancestors', nearest first, in one transaction.
    ///
    /// It is what a Round samples, so its permissions narrow along one state of the tree.
    async fn committed_lineage(
        &self,
        id: SessionId,
    ) -> Result<(SessionRecord, Vec<SessionRecord>), StoreError>;
    /// The profiles that Rounds of the unarchived Sessions this node knows may read from now on,
    /// each with the Sessions that name it.
    ///
    /// They are read in one transaction, whichever node holds the Sessions. A Session names one in
    /// its committed view, and in each that view becomes as the Session consumes its pending
    /// commands, a prefix at a time.
    async fn profiles_in_use(&self) -> Result<BTreeMap<ProfileName, Vec<SessionName>>, StoreError>;
    /// The profiles that the tree of `root` uses as this node has it, each with one of the Sessions
    /// that use it; those that the commands waiting here name count too.
    async fn profiles_in_tree(
        &self,
        root: SessionId,
    ) -> Result<BTreeMap<ProfileName, SessionName>, StoreError>;
    /// Find the one of [`Store::sessions`] that `selector` names, or why there is none, read in
    /// one transaction.
    ///
    /// A name finds an unarchived Session, and an ID one that is archived too, whichever node holds
    /// it.
    ///
    /// A name that only archived Sessions had fails with `Archived`, and so does the ID of a root
    /// that was archived before this node had a row for it. Anything else is `Unknown`.
    async fn look_up(
        &self,
        selector: &SessionSelector,
    ) -> Result<Result<SessionRecord, SessionLookupError>, StoreError>;
    /// The unarchived Session called `name`, in its effective view.
    async fn session_by_name(&self, name: &str) -> Result<Option<SessionRecord>, StoreError>;
    /// The unarchived Sessions this one delegated to, in creation order and effective view.
    async fn children(&self, parent: SessionId) -> Result<Vec<SessionRecord>, StoreError>;

    // ---- The control plane (writer: this node's replica, by applying what is committed)
    /// How far this node has applied the Space's control plane.
    async fn control_plane(&self) -> Result<ControlPlane, StoreError>;
    /// The index of the last log entry this node applied; none before the first.
    ///
    /// It changes after every transaction that applies the control plane here, whichever node
    /// sent the commands: whoever follows the control plane waits on it and reads the store
    /// again.
    fn applied(&self) -> watch::Receiver<Option<u64>>;

    /// Which nodes of the Space are in contact, as this node can tell now and from now on.
    fn contact(&self) -> watch::Receiver<Contact>;
    /// The absences that roots on this node have heard of, each root with the latest one of each
    /// node: it was told of it, or went on here for it.
    ///
    /// `main` alone is told that a node is gone.
    async fn absences_heard_of(
        &self,
        main: Option<SessionId>,
    ) -> Result<Vec<(SessionRecord, AbsenceId)>, StoreError>;
    /// Wait until this node may write to the trees it holds, which it may unless it is out of
    /// contact for too long.
    async fn until_in_contact(&self) -> Result<(), StoreError>;

    // ---- Roots (writer: the Space's control plane, which this node's rows follow)
    /// Have the control plane give a root name a Session, and read which root the request was
    /// given.
    ///
    /// When an unarchived root holds the name, `if_taken` says whether that root is the one
    /// given or `root` is listed under a numbered name. A listed root starts on this node, in its
    /// default working directory, and has its row when this returns.
    ///
    /// `command` identifies the request. Sent again, it changes nothing and reads the root the
    /// first decision gave. That root may be one another node holds, or archived by now.
    async fn create_root(
        &self,
        command: CommandId,
        root: NewRoot,
        if_taken: IfTaken,
    ) -> Result<SessionId, SubmitError>;

    // ---- Holders (writer: the control plane, as the node that holds a tree asks)
    /// Where a Session works that starts on this node, or comes to it from another, until the owner
    /// says otherwise.
    fn default_working_dir(&self) -> WorkingDir;
    /// How the tree of `session` came to this node since the Session's Log was last written.
    ///
    /// None when it was written last in the hold the tree is in now, or the Session was created in
    /// it. A takeover since then counts before a roam after it: what the node it took the tree from
    /// had done may be missing from the Log.
    async fn arrival(&self, session: SessionId) -> Result<Option<Arrival>, StoreError>;
    /// What stands in the way now of the tree of `root`, which this node holds, going to `to`; none
    /// when it can go.
    ///
    /// `to` says itself whether it can hold the tree, going by what this node says the tree uses.
    async fn roam_obstacle(
        &self,
        root: SessionId,
        to: NodeId,
    ) -> Result<Option<RoamObstacle>, StoreError>;
    /// Have `to` ready to hold the paused tree of `root`; why it is not, none when it is.
    ///
    /// `to` gets some time to receive every commit to the tree and every input that waits here for
    /// it, and then says whether it can hold the tree as it has it, with the inputs it accepted
    /// itself.
    async fn prepare_holder(
        &self,
        root: SessionId,
        to: NodeId,
    ) -> Result<Option<RoamFailure>, StoreError>;
    /// Have the control plane give the tree of `root` to `to`, as `command`, unless the hold `held`
    /// has ended.
    ///
    /// It returns once what became of the tree is certain, however long that takes: a command whose
    /// decision does not reach this node may still take effect, so it is withdrawn first.
    async fn change_holder(
        &self,
        command: CommandId,
        root: SessionId,
        held: Epoch,
        to: NodeId,
        cause: HolderChangeCause,
    ) -> Result<HolderChangeOutcome, StoreError>;
    /// Withdraw `command`, which may have been handed over by [`Store::change_holder`] before a
    /// restart; what became of the tree, as that one returns it.
    async fn withdraw_holder_change(
        &self,
        command: CommandId,
    ) -> Result<HolderChangeOutcome, StoreError>;

    /// How the tree of `root` stands for being taken over by this node, whose copy first takes what
    /// more of it the connected members have.
    ///
    /// It takes nothing when this node holds the tree, or the tree can come by itself. Either may
    /// come to be so while it takes some, and that is the answer then. A copy that stopped stays
    /// where it is.
    async fn prepare_takeover(&self, root: SessionId) -> Result<BeforeTakeover, StoreError>;
    /// Have the control plane give the tree of `root` to this node, which `by` allows, unless the
    /// hold `held` has ended, or answer that the root is archived.
    ///
    /// Once this returns, that hold has ended, or `by` allows it no more. This node holds the tree
    /// then, unless another change of its holder came first or the node that holds it is back. A
    /// decision that does not reach this node may still make it the holder later.
    async fn take_over(
        &self,
        root: SessionId,
        held: Epoch,
        by: TakeoverBy,
    ) -> Result<Result<(), SessionArchived>, SubmitError>;

    // ---- Subtrees (writers: whoever halts one, through the Inbox; and of an archive, the control
    //      plane for a root and the holder of the tree for a child)
    /// Archive a Session with its unarchived subtree, or answer that it was archived already.
    ///
    /// The control plane archives a root, whichever node holds it, and this node a child it holds.
    /// Once this returns, each Session of the subtree is archived and its name is free, and the
    /// node that holds the tree has given each its halt, or does as it applies the archive. The
    /// halt of a root comes from the control plane, any other's from its parent, whoever asked for
    /// the archive, and each says that `by` did, or the owner when there is none. Only the owner
    /// archives a root.
    ///
    /// A root this node knows to be archived is answered without the control plane.
    async fn archive(
        &self,
        top: SessionId,
        by: Option<SessionRef>,
        at: DateTime<Utc>,
    ) -> Result<Result<(), SessionArchived>, SubmitError>;
    /// The Sessions of the subtree under `top` that this node gave the halt that `top` was given as
    /// `halt`, `top` first; the halt of an archive too.
    ///
    /// A halt is a recorded fact, so this reads the same at any later time. The node that holds the
    /// tree has given it to each Session it halts once `top` has it.
    async fn halted(&self, top: SessionId, halt: EventId) -> Result<Vec<SessionRef>, StoreError>;
    /// Whether a halt waits in the Session's Inbox.
    ///
    /// It waits from the transaction that wrote it until the Session's actor consumes it, which it
    /// does only between Runs: once none waits, every Run a halt stopped has ended.
    async fn halt_waits(&self, session: SessionId) -> Result<bool, StoreError>;

    // ---- Log (writer: the owning Session actor)
    /// Read immutable facts in structural order after an optional position.
    ///
    /// Fails with `UnknownSession` when this node has no such Session, or has it no more: one
    /// created here after another node had taken its tree over goes with what was left out.
    async fn log(
        &self,
        session: SessionId,
        after: Option<LogPos>,
    ) -> Result<Vec<Entry>, StoreError>;
    /// Read at most `limit` entries immediately before `before`, or before the end without it, in
    /// structural order; fewer means the read reached the start of the Log.
    async fn log_before(
        &self,
        session: SessionId,
        before: Option<LogPos>,
        limit: usize,
    ) -> Result<Vec<Entry>, StoreError>;
    /// Fold a child's unconsumed inputs, then its Log, newest first through `ChildStateFold`,
    /// reading only as far back as the fold needs.
    async fn child_state(&self, child: SessionId) -> Result<ChildState, StoreError>;
    /// Atomically append facts and consume their Inbox inputs after checking ownership and
    /// positions.
    ///
    /// Fails with [`StoreError::OutOfContact`] while this node may not write to the trees it holds.
    ///
    /// While a halt waits, also in the commit that consumes it, the Session starts nothing: a
    /// commit that creates a child or sends a message or delegation is rejected as `Halted`, and
    /// any other is written without its boundaries. Otherwise a child a fact creates gets its row
    /// from that creation record before any delivery, so a delegation's message reaches it in the
    /// same commit.
    async fn commit(
        &self,
        session: SessionId,
        commit: Arc<Commit>,
    ) -> Result<CommitOutcome, StoreError>;
    /// Restore a recorded request plan and verify its complete content address.
    async fn plan(&self, hash: &ContentHash) -> Result<ContextPlan, StoreError>;
    /// Find where a channel message with this protocol ID was consumed.
    ///
    /// Commands recorded as inputs, such as backtracks, never match.
    async fn consumed_message(
        &self,
        protocol: &str,
        account: &str,
        conversation: &str,
        message: &str,
    ) -> Result<Option<ConsumedMessage>, StoreError>;

    // ---- Inbox (any producer may submit, on any node; only the Session actor consumes through
    //      Commit)
    /// Atomically accept Events with a connection's state, and with it the protocol update and a
    /// delivery outcome, if any.
    ///
    /// A halt given to the Session at the top of a subtree goes to every Session under it in the
    /// same transaction on the node that holds the tree, so the subtree stops as one.
    ///
    /// An Event for a Session another node holds waits here, is handed to that node, and leaves
    /// once this node's copy shows it consumed; one that node refuses leaves too.
    ///
    /// Returns how each Event was accepted, in input order. One that is refused is not written, and
    /// everything else commits all the same. Accepting an update key twice is an error: the
    /// connection checks it before preparing.
    async fn accept(
        &self,
        events: &[Event],
        connection: Option<&ConnectionWrite>,
    ) -> Result<Vec<Accepted>, StoreError>;
    /// Check durable update acceptance before preparing attachments or creating Sessions.
    async fn connection_update_seen(&self, key: &str, update: &str) -> Result<bool, StoreError>;
    /// Read the state owned by one channel connection.
    async fn connection(&self, key: &str) -> Result<Option<serde_json::Value>, StoreError>;
    /// Read recent failed or uncertain deliveries in reverse commit order.
    async fn delivery_failures(&self, key: &str) -> Result<Vec<DeliverySettlement>, StoreError>;
    /// Find the connection's delivery to `target` whose confirmed parts include the protocol
    /// message `message`, if the Log still has the entry it delivered.
    async fn delivered_message(
        &self,
        key: &str,
        target: &str,
        message: &str,
    ) -> Result<Option<Delivery>, StoreError>;
    /// Read unconsumed inputs in acceptance order.
    async fn pending(&self, session: SessionId) -> Result<Vec<Event>, StoreError>;

    // ---- Schedules (each row folds its Session's own facts)
    /// The schedules of every unarchived Session, or of one, in their effective view.
    ///
    /// That is the committed rows with the owners' pending cancels and the pending reminders
    /// applied.
    async fn schedules(&self, session: Option<SessionId>) -> Result<Vec<Schedule>, StoreError>;
    /// The schedules of unarchived Sessions whose reminders this node gives, in their effective
    /// view.
    ///
    /// They are those of the Sessions it holds, and of those whose node is gone for so long that it
    /// gives none. Several nodes may give one then, under one identity.
    async fn schedules_given_here(&self) -> Result<Vec<Schedule>, StoreError>;

    // ---- Identity, generations and wiring (writers: the control plane for registrations,
    //      the Registry for this node's references)
    /// Read the accepted registrations and this node's references, restored at startup.
    async fn registry(&self) -> Result<RegistryState, StoreError>;
    /// Offer `registration` to the control plane as `command`; returns how it was decided.
    ///
    /// Nothing changes on this node: it follows through an accepted registration with
    /// [`Store::follow`]. A command offered again changes nothing and reads its first decision.
    /// The content the registration names goes to the member that decides it first. Fails with
    /// [`StoreError::Artifact`] or [`StoreError::Blob`] when this node does not hold that
    /// content, and with [`ControlError`] when no decision on it reached this node.
    async fn register(
        &self,
        command: CommandId,
        registration: &Registration,
    ) -> Result<RegistrationDecision, SubmitError>;
    /// How the control plane decided the registration offered as `command`; none when it
    /// decided no such command.
    async fn registration_decision(
        &self,
        command: CommandId,
    ) -> Result<Option<RegistrationDecision>, StoreError>;
    /// The registrations accepted after the last one this node followed through, in order.
    async fn unfollowed(&self) -> Result<Vec<Registration>, StoreError>;
    /// Atomically write what one follow changes on this node.
    ///
    /// Fails unless it goes through an accepted registration after the last this node followed
    /// through.
    async fn follow(&self, write: &FollowWrite) -> Result<(), StoreError>;
    /// Atomically record a registration of this node's own intent, which the control plane
    /// does not see.
    ///
    /// Fails unless it is this node's, and its number the one after the node's latest.
    async fn record_node_registration(
        &self,
        registration: &NodeRegistration,
    ) -> Result<(), StoreError>;
    /// Record that a generation on trial is healthy on this node with the code it runs, keeping
    /// its rollback target.
    async fn promote(&self, generation: GenerationCode) -> Result<(), StoreError>;
    /// Atomically move this node's references, start the trials the moves bring, and record
    /// attributable failures and a notice.
    async fn activate(&self, change: &ActivationWrite) -> Result<(), StoreError>;
    /// Remove every component file but `hashes` and those the store keeps for a registration
    /// whose command is neither rejected nor followed through on this node yet.
    async fn retain_artifacts(
        &self,
        hashes: &std::collections::HashSet<ContentHash>,
    ) -> Result<(), StoreError>;
    /// Read component bytes by address, asking the other members when this node lacks them.
    ///
    /// Bytes another member gives count only once they match `hash`, and are stored before they
    /// are returned; a member that gives other bytes is passed over. `wait` says whether
    /// members this node does not reach are waited for. Fails with [`FetchError::Unobtained`]
    /// when no member gave the bytes.
    async fn fetch_artifact(
        &self,
        hash: &ContentHash,
        wait: FetchWait,
    ) -> Result<Vec<u8>, FetchError>;
    /// The component bytes this node itself holds at `hash`; none when it holds none that match
    /// the address. No other member is asked.
    async fn held_artifact(&self, hash: &ContentHash) -> Result<Option<Vec<u8>>, StoreError>;
    /// Persist immutable component bytes separately from removable history blobs.
    async fn put_artifact(&self, bytes: &[u8]) -> Result<ContentHash, StoreError>;
    /// Read component bytes this node is to hold itself, such as those it just built; fails
    /// with [`StoreError::Artifact`] when it holds none that match the address.
    async fn artifact(&self, hash: &ContentHash) -> Result<Vec<u8>, StoreError>;

    // ---- Blobs (content-addressed, idempotent writes)
    /// Persist content the Agent or the owner may read by path, such as an attachment, an image
    /// or a long tool result, before recording its content address.
    async fn put_blob(&self, bytes: &[u8]) -> Result<ContentHash, StoreError>;
    /// Read blob bytes by address, asking the other members when this node lacks them.
    ///
    /// Bytes another member gives count only once they match `hash`, and are stored before they
    /// are returned; a member that gives other bytes is passed over. `wait` says whether
    /// members this node does not reach are waited for. Fails with [`FetchError::Unobtained`]
    /// when no member gave the bytes.
    async fn fetch_blob(&self, hash: &ContentHash, wait: FetchWait) -> Result<Vec<u8>, FetchError>;
    /// The blob bytes this node itself holds at `hash`; none when it holds none that match the
    /// address. No other member is asked.
    async fn held_blob(&self, hash: &ContentHash) -> Result<Option<Vec<u8>>, StoreError>;
    /// Read blob bytes this node is to hold itself, such as a local attachment; fails with
    /// [`StoreError::Blob`] when it holds none that match the address.
    async fn get_blob(&self, hash: &ContentHash) -> Result<Vec<u8>, StoreError>;
    /// This node's path of a blob, which the Agent reads with its tools; the file holds the bytes
    /// as written.
    fn blob_path(&self, hash: &ContentHash) -> PathBuf;

    // ---- Evidence (content-addressed, idempotent writes)
    /// Persist evidence of a mapper call, such as its record or a response it read, addressed by
    /// its bytes; nothing reads it by path.
    async fn put_evidence(&self, bytes: &[u8]) -> Result<ContentHash, StoreError>;
    /// Read evidence and verify it matches its address.
    async fn evidence(&self, hash: &ContentHash) -> Result<Vec<u8>, StoreError>;
}

/// An immutable request plan whose complete content address is computed once before committing.
pub struct PlanWrite {
    plan: ContextPlan,
    hash: ContentHash,
}

impl PlanWrite {
    /// Prepare a plan for atomic acceptance with its Attempt, without changing storage.
    pub fn new(plan: ContextPlan) -> Result<Self, StoreError> {
        let hash = plan.hash().map_err(StoreError::backend)?;
        Ok(Self { plan, hash })
    }

    /// The address of the complete plan, independent of its storage representation.
    pub fn hash(&self) -> ContentHash {
        self.hash
    }

    /// The exact content accepted with the Attempt and shared with the request sender.
    pub fn plan(&self) -> &ContextPlan {
        &self.plan
    }
}

/// A root Session to list in the root directory, the authority over root names.
#[derive(Clone)]
pub struct NewRoot {
    /// The identity the root has if this request lists it.
    pub id: SessionId,
    /// Requested root name, one segment.
    pub name: SessionName,
    /// Registered profile the Session starts with.
    pub profile: ProfileName,
    /// Creation time for display.
    pub created_at: DateTime<Utc>,
}
