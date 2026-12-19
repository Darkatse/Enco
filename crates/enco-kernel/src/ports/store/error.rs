//! Why a storage operation or a commit precondition failed.
use super::Unavailable;
use enco_core::*;

/// A failed storage operation or commit precondition.
#[derive(Debug, Clone, thiserror::Error)]
pub enum StoreError {
    /// A Commit must append at least one fact.
    #[error("commit must contain at least one entry")]
    EmptyCommit,
    /// The caller does not own this Session generation.
    #[error("session {session} is fenced: binding is {binding:?}, commit epoch is {epoch:?}")]
    Fenced {
        /// Session being committed.
        session: SessionId,
        /// Current execution owner.
        binding: Binding,
        /// Generation supplied by the writer.
        epoch: Epoch,
    },
    /// The append would leave a gap or overwrite a fact.
    #[error("session {session}: expected next position {expected:?}, got {got:?}")]
    OutOfOrder {
        /// Session being committed.
        session: SessionId,
        /// Required next Log position.
        expected: LogPos,
        /// Position supplied by the writer.
        got: LogPos,
    },
    /// Input consumption does not match accepted facts.
    #[error("inbox: {0}")]
    Inbox(String),
    /// The target Session does not exist.
    #[error("unknown session {0}")]
    UnknownSession(SessionId),
    /// A Session's facts name a schedule it never created.
    #[error("session {session} has no schedule {schedule}")]
    UnknownSchedule {
        /// Session whose commit names the schedule.
        session: SessionId,
        /// Schedule it never created.
        schedule: ScheduleId,
    },
    /// Immutable bytes are missing or do not match their address.
    #[error("blob {0} is corrupt or missing")]
    Blob(ContentHash),
    /// This node lacks a blob and obtained it from no other member: none that answered holds
    /// it.
    #[error("this node lacks blob {blob}, and no other node gave it{}", not_reached(.unreached))]
    BlobUnobtained {
        /// The blob this node lacks.
        blob: ContentHash,
        /// The members that could not be asked or did not answer, by name; empty when every
        /// other member answered, or there is none.
        unreached: Vec<NodeName>,
    },
    /// Recorded evidence is missing or does not match its address.
    #[error("evidence {0} is corrupt or missing")]
    Evidence(ContentHash),
    /// A plan or one of its storage dependencies is missing or fails content verification.
    #[error("plan {hash}: {reason}")]
    Plan {
        /// Address of the complete plan being restored.
        hash: ContentHash,
        /// The missing dependency or invalid stored content.
        reason: String,
    },
    /// Component bytes are missing or do not match their address.
    #[error("artifact {0} is corrupt or missing")]
    Artifact(ContentHash),
    /// This node lacks an artifact and obtained it from no other member: none that answered
    /// holds it.
    #[error("this node lacks artifact {artifact}, and no other node gave it{}", not_reached(.unreached))]
    ArtifactUnobtained {
        /// The artifact this node lacks.
        artifact: ContentHash,
        /// The members that could not be asked or did not answer, by name; empty when every
        /// other member answered, or there is none.
        unreached: Vec<NodeName>,
    },
    /// A referenced registry record does not exist.
    #[error("unknown generation {0}")]
    UnknownGeneration(GenerationId),
    /// The authority uses another schema version; opening it never deletes or migrates data.
    #[error(
        "database schema version {found} does not match this Enco ({expected}); {}",
        if .found > .expected { "upgrade Enco" } else { "migrate the database by hand or recreate it" }
    )]
    SchemaVersion {
        /// Version recorded in the database.
        found: u32,
        /// Version understood by this binary.
        expected: u32,
    },
    /// Another store has the database open; a database is used by one at a time.
    #[error("the database is already open in another Enco")]
    InUse,
    /// The Space was founded at another version than this host speaks; nothing was changed.
    #[error("Space version {found} does not match this Enco ({expected})")]
    SpaceVersion {
        /// Version the Space records.
        found: u32,
        /// Version this binary speaks.
        expected: u32,
    },
    /// The store's Space has not been founded, and the store opens only a founded one.
    #[error("the store's Space is not founded")]
    NotFounded,
    /// The store was created to join a Space, and this node's own record has not reached it.
    #[error("the store was created to join a Space, and has not finished joining it")]
    JoinUnfinished,
    /// The store was created to found a Space of its own; a node joins one with a new store.
    #[error("the store was created to found a Space of its own, not to join one")]
    CreatedToFound,
    /// The store was created to join a Space; a node founds one with a new store.
    #[error("the store was created to join a Space, not to found one")]
    CreatedToJoin,
    /// The control plane takes no command from this node now: nothing happened.
    #[error(transparent)]
    ControlPlaneUnavailable(Unavailable),
    /// The member that leads the control plane was handed the command and took nothing, so
    /// nothing happened. The failure is that member's: this node's store is whole.
    #[error("{leader}, which leads the control plane, took nothing: {cause}")]
    LeaderTookNothing {
        /// The member that leads.
        leader: NodeName,
        /// Why it took nothing.
        cause: NotTaken,
    },
    /// The control plane took the command, or may have, and no decision reached this node: it
    /// may yet take effect.
    #[error("the control plane did not decide command {command}: {reason}")]
    Undecided {
        /// The command it took, or may have.
        command: CommandId,
        /// Why no decision appeared.
        reason: String,
    },
    /// The storage engine or filesystem operation failed.
    #[error("storage: {0}")]
    Backend(String),
}

/// Why the member that leads the control plane took nothing of a command handed to it.
///
/// Its text speaks of that member, so whoever shows it names the member first.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NotTaken {
    /// Its voter stopped after a failure; it takes nothing until its host restarts.
    #[error("its control plane has stopped: {reason}")]
    Stopped {
        /// Why the voter stopped.
        reason: String,
    },
    /// A fault of its store kept it from taking the command.
    #[error("{reason}")]
    Failed {
        /// The fault, as that member gives it.
        reason: String,
    },
    /// It went on lacking content the command names, after this node brought what it lacked.
    #[error("it still lacked content the command names after this node brought it {rounds} times")]
    Lacking {
        /// How many times this node brought it what it lacked.
        rounds: u32,
    },
}

/// The members `unreached` as the end of a sentence that names them; empty for none.
fn not_reached(unreached: &[NodeName]) -> String {
    if unreached.is_empty() {
        return String::new();
    }
    let names: Vec<String> = unreached.iter().map(ToString::to_string).collect();
    format!("; no answer from {}", names.join(", "))
}
