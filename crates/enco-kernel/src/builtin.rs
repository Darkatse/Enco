//! The kernel's own tools: what each is to the model, and the arguments it takes. A Session's
//! dispatch answers them.
use crate::limits;
use enco_core::*;
use schemars::JsonSchema;
use serde::Deserialize;

pub(crate) const REPLY_SKIP: &str = "reply_skip";
pub(crate) const SESSION_SEND: &str = "session_send";
pub(crate) const SESSION_HALT: &str = "session_halt";
pub(crate) const SESSION_ARCHIVE: &str = "session_archive";
pub(crate) const SELF_ROAM: &str = "self_roam";
pub(crate) const SCHEDULE_CREATE: &str = "schedule_create";
pub(crate) const SCHEDULE_LIST: &str = "schedule_list";
pub(crate) const SCHEDULE_CANCEL: &str = "schedule_cancel";
/// The tools that act on child Sessions, absent where delegation is too deep.
pub(crate) const DELEGATION: [&str; 3] = [SESSION_SEND, SESSION_HALT, SESSION_ARCHIVE];

/// A tool the kernel itself defines and answers.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum KernelTool {
    /// Ends the reply without sending it.
    ReplySkip,
    /// Sends a child Session a message, which is delivered with the call's settlement.
    SessionSend,
    /// Stops a child Session's subtree, and waits until it has.
    Child(ChildCall),
    /// Reads or changes this Session's schedules, in the order of the calls, as each settles.
    Schedule(ScheduleCall),
    /// Decides to go to another node, which the root does with its tree once its Round has ended.
    Roam,
}

/// How a call stops a child Session and its children.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ChildCall {
    /// Halts them; another message continues.
    Halt,
    /// Archives them, which halts them for good and frees their names.
    Archive,
}

/// A scheduling call, answered from this Session's effective schedules when it settles.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ScheduleCall {
    /// Creates a schedule with the settlement.
    Create,
    /// Lists the active schedules.
    List,
    /// Cancels one of the active schedules with the settlement.
    Cancel,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CreateArguments {
    /// A future time for one reminder, in RFC 3339 with a UTC offset, such as
    /// `2026-10-24T09:00:00+08:00`.
    pub at: Option<String>,
    /// A rule for repeating reminders: minute hour day month weekday.
    pub cron: Option<String>,
    /// The IANA time zone a cron rule follows, such as `Asia/Shanghai`; the owner's by default.
    pub timezone: Option<String>,
    /// The text delivered to this Session when the reminder is due.
    pub message: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CancelArguments {
    /// The schedule to stop, as `schedule_list` shows it.
    pub id: ScheduleId,
}

impl KernelTool {
    /// Every kernel tool, in catalog order.
    pub const ALL: [Self; 8] = [
        Self::Schedule(ScheduleCall::Create),
        Self::Schedule(ScheduleCall::List),
        Self::Schedule(ScheduleCall::Cancel),
        Self::ReplySkip,
        Self::SessionSend,
        Self::Child(ChildCall::Halt),
        Self::Child(ChildCall::Archive),
        Self::Roam,
    ];

    /// The name the model calls it by.
    pub fn name(self) -> &'static str {
        match self {
            Self::ReplySkip => REPLY_SKIP,
            Self::SessionSend => SESSION_SEND,
            Self::Child(ChildCall::Halt) => SESSION_HALT,
            Self::Child(ChildCall::Archive) => SESSION_ARCHIVE,
            Self::Schedule(ScheduleCall::Create) => SCHEDULE_CREATE,
            Self::Schedule(ScheduleCall::List) => SCHEDULE_LIST,
            Self::Schedule(ScheduleCall::Cancel) => SCHEDULE_CANCEL,
            Self::Roam => SELF_ROAM,
        }
    }

    /// Whether a call to it must be the only one of its reply: it says how the turn ends.
    pub fn ends_turn(self) -> bool {
        match self {
            Self::ReplySkip | Self::Roam => true,
            Self::SessionSend | Self::Child(_) | Self::Schedule(_) => false,
        }
    }

    /// The tool as the model is offered it.
    pub fn spec(self) -> Result<ToolSpec, SchemaError> {
        let name = self.name();
        match self {
            Self::SessionSend => ToolSpec::of::<SendArguments>(
                name,
                "Send a task or follow-up message to a child Session. The call returns once the message is accepted; when its replies go to you, its answer arrives later as an incoming message. A new child starts with an empty history, so write the full goal, background, constraints, expected result and how to verify it; an existing child keeps its history.",
                Effect::ReadOnly,
            ),
            Self::Child(ChildCall::Halt) => ToolSpec::of::<ChildArguments>(
                name,
                "Halt one of your child Sessions and its children, waiting until their work has stopped. Commands they left running are stopped as well. Unanswered messages sent to them before the halt are left unanswered; send another message to continue.",
                Effect::Idempotent,
            ),
            Self::Child(ChildCall::Archive) => ToolSpec::of::<ChildArguments>(
                name,
                "Halt one of your child Sessions and its children, then archive them. An archived Session accepts no more messages, and its name can be used for a new child Session.",
                Effect::Idempotent,
            ),
            Self::Schedule(ScheduleCall::Create) => ToolSpec::of::<CreateArguments>(
                name,
                format!(
                    "Create a reminder delivered to this Session, even if Enco restarts. Give exactly \
                     one of at and cron; cron occurrences must be at least {} minutes apart. If Enco \
                     was not running, only the latest missed occurrence is delivered.",
                    limits::MIN_RECURRENCE_INTERVAL.as_secs() / 60
                ),
                Effect::ReadOnly,
            ),
            Self::Schedule(ScheduleCall::List) => Ok(ToolSpec {
                name: name.into(),
                description: "List this Session's active schedules, with their rules and next occurrences.".into(),
                input_schema: InputSchema::empty(),
                effect: Effect::ReadOnly,
            }),
            Self::Schedule(ScheduleCall::Cancel) => ToolSpec::of::<CancelArguments>(
                name,
                "Stop future occurrences of one of this Session's active schedules. Reminders \
                 already delivered are unaffected. Fails when the schedule is not this Session's \
                 or is no longer active.",
                Effect::ReadOnly,
            ),
            Self::Roam => ToolSpec::of::<RoamArguments>(
                name,
                "Go to another node and carry on there. Go when most of the work is there, or when this machine is about to sleep, shut down or go offline: until it is back, the owner cannot reach you, and your reminders do not reach the owner. For a few calls, name that node in a tool's `node` instead and stay here. The decision is yours; you do not need to ask first.\n\nYou take your history, your child Sessions and your schedules with you, and start in that node's default working directory. The files here and edits you have not applied stay behind.\n\nYou leave once this turn ends and your child Sessions have finished the step they are in, so finish what you have to do here first, then call this alone. If the node you go to sleeps or loses its network, the owner cannot reach you until it is back.",
                Effect::ReadOnly,
            ),
            Self::ReplySkip => Ok(ToolSpec {
                name: name.into(),
                description: "End your turn without sending a reply. Use it only when nobody is waiting for a reply, for example after a reminder; otherwise the call fails. Call it by itself, after any other work. Text you write alongside it is not sent, but stays in your history for later.".into(),
                input_schema: InputSchema::empty(),
                effect: Effect::ReadOnly,
            }),
        }
    }
}

/// The declarations of the kernel's own tools, for whoever declares every tool of a host.
pub fn builtin_tool_specs() -> Result<Vec<ToolSpec>, SchemaError> {
    KernelTool::ALL.into_iter().map(KernelTool::spec).collect()
}

/// The code behind every kernel tool.
pub(crate) fn code() -> NativeCode {
    NativeCode {
        name: "kernel-builtin".into(),
        version: env!("CARGO_PKG_VERSION").into(),
    }
}

/// What `reply_skip` answers when it ends the reply.
pub(crate) const REPLY_SKIPPED: &str =
    "Nothing was sent, including any text you wrote with this call.";

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SendArguments {
    /// The child Session's short name: one segment without slashes or whitespace.
    pub to: String,
    /// The task or follow-up message to send.
    pub text: String,
    /// The profile for a new child Session; omit when sending to an existing child.
    pub profile: Option<String>,
    /// The working directory for a new child Session: relative to yours, absolute, or starting
    /// with ~ or $ENCO_HOME; omit to use yours, and for an existing child.
    pub working_dir: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct RoamArguments {
    /// Where to go: a node's name, as `self_status` lists it.
    pub node: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ChildArguments {
    /// The child Session's short name, as `session_send` takes it.
    pub session: String,
}
