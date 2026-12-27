use enco_core::*;
use enco_host::membership::RelayChange;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub(crate) struct Request {
    pub id: u64,
    #[serde(flatten)]
    pub command: Command,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Command {
    Send {
        session: String,
        text: String,
        files: Vec<std::path::PathBuf>,
        event_id: EventId,
        /// Whether to subscribe to `session` too, from before it has the input: what becomes of the
        /// input is in its Log.
        subscribe: bool,
    },
    Subscribe {
        session: String,
    },
    Cancel {
        session: String,
    },
    Halt {
        session: String,
    },
    /// Asks the root `session` to go to `node`, and subscribes to it from before that: what comes
    /// of it is in its Log.
    Roam {
        session: String,
        node: NodeName,
        event_id: EventId,
    },
    /// Has this node take over the root `session`, or says what that would mean until the owner
    /// confirms it.
    Takeover {
        session: String,
        confirm: bool,
    },
    Archive {
        session: String,
    },
    Backtrack {
        session: String,
        to: enco_core::LogPos,
        event_id: EventId,
    },
    // Empty struct variants retain deny_unknown_fields for argument-free commands.
    Schedules {},
    CancelSchedule {
        schedule_id: ScheduleId,
    },
    Memories {},
    ForgetMemory {
        memory_id: MemoryId,
    },
    Status {
        output: Output,
    },
    Sessions {
        archived: bool,
    },
    Log {
        session: String,
        after: Option<LogPos>,
    },
    Apply {
        output: Output,
        reason: Option<Reason>,
    },
    History {
        output: Output,
        query: enco_host::development::HistoryQuery,
    },
    Rewind {
        output: Output,
        arguments: enco_host::development::RewindArguments,
    },
    Rollback {},
    PluginScaffold {
        name: PluginName,
    },
    PluginRename {
        output: Output,
        name: PluginName,
        to: PluginName,
        reason: Option<Reason>,
    },
    Inspect {
        session: String,
        attempt_id: Option<AttemptId>,
    },
    SetWorkingDir {
        session: String,
        path: std::path::PathBuf,
        /// Where the owner gave the command: a relative `path` starts there, which has a meaning
        /// only for a Session on this node.
        cwd: std::path::PathBuf,
    },
    SetProfile {
        session: String,
        profile: enco_core::ProfileName,
    },
    SafeMode {
        enabled: bool,
    },
    /// Carries a secret's value: the daemon never logs this request.
    SetSecret {
        name: SecretName,
        value: String,
        scope: Scope,
    },
    RemoveSecret {
        name: SecretName,
        scope: Scope,
    },
    Secrets {
        output: Output,
    },
    /// Its answer carries a ticket, which the daemon never logs.
    Invite {},
    Nodes {
        output: Output,
    },
    /// Removes the member `name` from the Space.
    RemoveNode {
        output: Output,
        name: NodeName,
    },
    /// Declares where this node is reached: `addresses` in place of the ones it declares, when
    /// given, and the relay as `relay` changes it.
    SetNode {
        output: Output,
        addresses: Option<Addresses>,
        relay: RelayChange,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum ServerMessage {
    Ok {
        id: u64,
        data: serde_json::Value,
    },
    Error {
        id: u64,
        code: String,
        message: String,
    },
    Entry {
        entry: Box<Entry>,
    },
}

/// Rendering happens beside the facts; clients choose the wire representation.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Output {
    Json,
    Document,
}
