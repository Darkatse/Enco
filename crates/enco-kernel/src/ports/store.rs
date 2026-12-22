use async_trait::async_trait;
use enco_core::*;
use std::path::PathBuf;
use tokio::sync::watch;
mod commit;
mod control;
mod error;
mod registry;
pub use commit::*;
pub use control::*;
pub use error::*;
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

    // ---- Sessions (each row folds its creation record, archive and own Log)
    /// List existing Sessions in their effective view.
    async fn sessions(&self) -> Result<Vec<SessionRecord>, StoreError>;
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
    /// Every unarchived Session with each view its Rounds may read from now on, read in one
    /// transaction.
    async fn unarchived_views(&self) -> Result<Vec<SessionViews>, StoreError>;
    /// Look up an unarchived Session by name, in its effective view, without creating it.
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

    // ---- Roots (writer: the Space's control plane, which this node's rows follow)
    /// The unarchived roots other nodes hold, in name order.
    ///
    /// A root is held by the node it was created to run on, also once that node was removed from
    /// the Space. This node has neither a row nor a Log for one that another node holds: it reads
    /// what the root directory lists.
    async fn roots_elsewhere(&self) -> Result<Vec<RootElsewhere>, StoreError>;
    /// Have the control plane give a root name a Session, and read the root the request was
    /// given.
    ///
    /// When an unarchived root holds the name, `if_taken` says whether that root is the one
    /// given or `root` is listed under a numbered name. A listed root starts on this node at
    /// epoch one, in this node's default working directory, and has its row when this returns.
    /// The root given may be one another node holds, which has no row here.
    ///
    /// `command` identifies the request. Sent again, it changes nothing and reads the root the
    /// first decision named, as the control plane has it by then.
    async fn create_root(
        &self,
        command: CommandId,
        root: NewRoot,
        if_taken: IfTaken,
    ) -> Result<GivenRoot, SubmitError>;
    /// Have the control plane archive a root, and read the Sessions its archive took, root
    /// first.
    ///
    /// Those are the root and the Sessions under it that this node holds and that were not
    /// archived yet. Each is archived when this returns, its name is free, and a halt from the
    /// archive waits in its Inbox: the root's comes from the control plane, a descendant's from
    /// its parent, and each records `at`. A root another node holds has no Session here, so there
    /// are none: that member halts and archives them when it applies the archive.
    ///
    /// `command` identifies the request. Sent again, it changes nothing and returns the same
    /// Sessions; a root that another request archived returns none. Fails with `UnknownSession`
    /// when the root directory lists no such root.
    async fn archive_root(
        &self,
        command: CommandId,
        root: SessionId,
        at: DateTime<Utc>,
    ) -> Result<Vec<SessionRef>, SubmitError>;

    // ---- Subtrees (writer: the holder of the Session at the top)
    /// Atomically halt the unarchived subtree under `top`; returns it top first.
    ///
    /// `top` receives the halt from `source`, a descendant from its parent; each says that `by`
    /// halted it, or the owner when there is none. An archived `top` writes nothing and returns
    /// no Sessions.
    async fn halt_subtree(
        &self,
        top: SessionId,
        source: EventSource,
        by: Option<SessionRef>,
        at: DateTime<Utc>,
    ) -> Result<Vec<SessionRef>, StoreError>;
    /// Atomically archive a child with its unarchived subtree; returns it child first.
    ///
    /// The archive is recorded for the child, from which its descendants are archived too, and
    /// their names are free at once. A halt from the archive waits in the Inbox of each: it comes
    /// from the Session's parent, whoever asked for the archive, and says that `by` did, or the
    /// owner when there is none. A root is archived by `archive_root`; naming one here is an
    /// error.
    async fn archive_child(
        &self,
        child: SessionId,
        by: Option<SessionRef>,
        at: DateTime<Utc>,
    ) -> Result<Vec<SessionRef>, StoreError>;
    /// Whether a halt waits in the Session's Inbox.
    ///
    /// It waits from the transaction that wrote it until the Session's actor consumes it, which it
    /// does only between Runs: once none waits, every Run a halt stopped has ended.
    async fn halt_waits(&self, session: SessionId) -> Result<bool, StoreError>;
    /// The archived Sessions on this node that have not taken the halt of their archive.
    ///
    /// The control plane archives a root's Sessions as this node applies the record, whichever
    /// node asked for it.
    async fn archived_to_halt(&self) -> Result<Vec<SessionId>, StoreError>;

    // ---- Log (writer: the owning Session actor)
    /// Read immutable facts in structural order after an optional position.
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
    /// Read the entry at `pos`, if the Log has one there.
    async fn log_entry(&self, session: SessionId, pos: LogPos)
    -> Result<Option<Entry>, StoreError>;
    /// Fold a child's unconsumed inputs, then its Log, newest first through `ChildStateFold`,
    /// reading only as far back as the fold needs.
    async fn child_state(&self, child: SessionId) -> Result<ChildState, StoreError>;
    /// Atomically append facts and consume their Inbox inputs after checking ownership and positions.
    ///
    /// A halt still waiting once the inputs are consumed rejects, as `Halted`, a commit that creates
    /// a child or sends a message or delegation, and drops its boundaries. Otherwise a child a fact
    /// creates gets its row from that creation record before any delivery, so a delegation's
    /// message reaches it in the same commit.
    async fn commit(&self, session: SessionId, commit: Commit)
    -> Result<CommitOutcome, StoreError>;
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

    // ---- Inbox (any producer may submit; only the Session actor consumes through Commit)
    /// Atomically accept Events with a connection's state, and with it the protocol update and a
    /// delivery outcome, if any.
    ///
    /// Returns how each Event was accepted, in input order. Accepting an update key twice is an
    /// error: the connection checks it before preparing.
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
    /// message `message`.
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
    /// content, and with [`ControlError`] when the control plane did not decide it here.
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
    /// Local path of a blob, which the Agent reads with its tools; the file holds the bytes as
    /// written.
    fn blob_path(&self, hash: &ContentHash) -> PathBuf;

    // ---- Evidence (content-addressed, idempotent writes)
    /// Persist evidence of a mapper call, such as its record or a response it read, addressed by
    /// its bytes; nothing reads it by path.
    async fn put_evidence(&self, bytes: &[u8]) -> Result<ContentHash, StoreError>;
    /// Read evidence and verify it matches its address.
    async fn evidence(&self, hash: &ContentHash) -> Result<Vec<u8>, StoreError>;
}

/// Which of the store's two kinds of content-addressed files an address is of.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum ContentKind {
    /// Component bytes, removed once nothing retains them.
    Artifact,
    /// Bytes that are kept, such as a source file or a configuration original.
    Blob,
}

impl std::fmt::Display for ContentKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Artifact => f.write_str("artifact"),
            Self::Blob => f.write_str("blob"),
        }
    }
}

/// Whether a content fetch waits for members this node does not reach.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FetchWait {
    /// The other members are asked once, and the fetch fails when none of them gave the bytes.
    Never,
    /// While some member is not reached, the members are asked again after each pause, for a
    /// while from the start of the fetch.
    ForUnreached,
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

/// State returned to the connection owner for atomic acceptance.
#[derive(Clone)]
pub struct ConnectionWrite {
    /// The connection-state key, `<protocol>:<account>`.
    pub key: String,
    /// Complete state snapshot owned by this connection.
    pub state: serde_json::Value,
    /// Protocol update accepted with this state, absent for outbound or cursor-only progress.
    pub update: Option<String>,
    /// Final settlement of a Log-derived delivery, if any.
    pub settlement: Option<DeliverySettlement>,
}

/// An unarchived root another node holds: this node has neither a row nor a Log for it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct RootElsewhere {
    /// The root's identity.
    pub id: SessionId,
    /// The root's name.
    pub name: SessionName,
    /// When it was created.
    pub created_at: DateTime<Utc>,
    /// The node that holds it.
    pub holder: Holder,
}

/// The other node that holds a root.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Holder {
    /// The node's name in the Space, or the one it had.
    pub name: NodeName,
    /// Whether the node was removed from the Space: then no member runs the root.
    pub removed: bool,
}

impl std::fmt::Display for Holder {
    /// The node's name, and that it was removed when it was.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.name.fmt(f)?;
        if self.removed {
            f.write_str(", which was removed from the Space")?;
        }
        Ok(())
    }
}

/// The root that a request to create one was given, as the control plane has it when read.
#[derive(Debug, Clone)]
pub enum GivenRoot {
    /// The root to use: it is not archived, and has its row on this node.
    Unarchived(SessionRecord),
    /// The root was archived since the request was decided. It accepts no input; a node that
    /// never ran it has no row for it.
    Archived(SessionId),
    /// The root is unarchived and another node holds it: this node has no row for it.
    Elsewhere(RootElsewhere),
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

/// One Session's views, from the one its Rounds read now to its effective view.
#[derive(Debug, Clone)]
pub struct SessionViews {
    /// The row its own Log and recorded facts give, which its Rounds and its descendants' Rounds
    /// read.
    pub committed: SessionRecord,
    /// The committed row after each pending Event in Inbox order, the last being the effective
    /// view; empty when nothing is pending.
    ///
    /// The actor consumes the commands acting on the Session in Inbox order, a prefix at a time,
    /// so any of these may become its committed view.
    pub ahead: Vec<SessionRecord>,
}

/// Where a channel message became a Session's input.
pub struct ConsumedMessage {
    /// The Session that consumed it.
    pub session: SessionId,
    /// Its position in that Session's Log.
    pub pos: LogPos,
    /// Whether its sender was the owner when it was accepted.
    pub owner: bool,
}

/// Whether an Event was newly accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Accepted {
    /// Accepted for the first time.
    New,
    /// The Event ID was already accepted.
    Duplicate,
    /// The target Session is archived and accepts no input.
    Archived,
    /// It names a schedule that is not active in the target Session's effective view.
    ///
    /// That is a reminder or an owner's cancel of a schedule that is cancelled, of a one-time
    /// schedule that has reminded already, or of none the Session created.
    ///
    /// The commands and reminders still in the Inbox count.
    Inactive,
}
