use crate::{
    ArrivalCause, AttemptId, AttemptPurpose, AttemptResult, CallId, CodeRef, CommandId,
    ContentHash, DateTime, Effect, Event, Failure, Introduction, LogPos, MappingOrigin, Message,
    NodeRef, Part, RoamFailure, Role, RoundId, RunId, ScheduleChange, ScheduleId, SessionRef,
    Settlement, StoredOutcome, ToolCall, ToolCode, ToolResult, Utc,
};
use serde::{Deserialize, Serialize};
use std::fmt;

/// One immutable fact at a structurally ordered position.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// Position assigned by the Session owner.
    pub pos: LogPos,
    /// Observation time for display, never for ordering.
    pub at: DateTime<Utc>,
    /// Accepted input or execution transition at this Log position.
    pub body: EntryBody,
}

/// Facts accepted by the Session owner.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EntryBody {
    /// Accept an Inbox Event into Session history and consume its row in the same Commit.
    EventConsumed {
        /// The complete Event accepted from this Session’s Inbox.
        event: Event,
    },
    /// A new Run was accepted.
    RunStarted {
        /// Run containing this fact.
        run: RunId,
    },
    /// A new execution boundary was accepted.
    RoundStarted {
        /// Run containing this fact.
        run: RunId,
        /// Round containing this fact.
        round: RoundId,
        /// Whether this Round uses only the lifeline.
        safe_mode: bool,
        /// Working directory pinned for this Round.
        working_dir: crate::WorkingDir,
    },
    /// Committed before calling the Provider; `plan` addresses the recorded ContextPlan.
    AttemptStarted {
        /// Round containing this fact.
        round: RoundId,
        /// Provider attempt associated with this fact.
        attempt: AttemptId,
        /// Purpose of this provider request.
        purpose: AttemptPurpose,
        /// Address of the frozen ContextPlan.
        plan: ContentHash,
        /// Composer code which constructed the frozen plan.
        composer: CodeRef,
        /// Provider code used by this Attempt.
        provider: CodeRef,
        /// Exact per-call parameters; credentials are never recorded.
        settings: crate::ProviderSettings,
    },
    /// A provider attempt completed or failed.
    AttemptSettled {
        /// Provider attempt associated with this fact.
        attempt: AttemptId,
        /// Durable settlement returned by the provider.
        result: AttemptResult,
        /// The recorded call that decoded the service's response.
        ///
        /// Absent when no response arrived, the request could not be built, the attempt was
        /// cancelled, or recovery wrote the settlement.
        origin: Option<MappingOrigin>,
    },
    /// Committed before execution. Calls rejected by dispatch do not receive this entry.
    ToolCallStarted {
        /// Round containing this fact.
        round: RoundId,
        /// Host identity of the proposed tool call.
        call: CallId,
        /// The tool, by the name the model called it by.
        tool: String,
        /// Who runs the call.
        executor: Executor,
        /// Mutation semantics used when recovering an unsettled call.
        effect: Effect,
    },
    /// One settlement per call proposed by a completed reply, including calls never dispatched.
    ToolCallSettled {
        /// Host identity of the proposed tool call.
        call: CallId,
        /// What the call came to; what it names was stored before this entry was committed.
        #[serde(flatten)]
        result: StoredOutcome,
        /// What the Session did for the call as it settled it, if anything.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        action: Option<CallAction>,
    },
    /// Another node introduced itself: a call named it before the Agent had been told what it is
    /// like.
    NodeIntroduced {
        /// What it said.
        introduction: Introduction,
    },
    /// All proposed calls have been settled and the Round has ended.
    RoundEnded {
        /// Round containing this fact.
        round: RoundId,
        /// Reason execution stopped.
        end: RoundEnd,
    },
    /// This Run will perform no more work.
    RunEnded {
        /// Run containing this fact.
        run: RunId,
        /// Reason execution stopped.
        end: RunEnd,
    },
    /// Replace the Transcript prefix through `upto` with `summary`; retain the original Log
    /// entries.
    Compacted {
        /// Inclusive Log position hidden by the summary.
        upto: LogPos,
        /// Model-generated replacement for the summarized history.
        summary: String,
        /// Provider attempt associated with this fact.
        attempt: AttemptId,
    },
    /// The root is leaving with its tree.
    ///
    /// From here on the change of holder may have been handed to the control plane, and nothing
    /// else is written in the tree until it is known what came of it.
    RoamStarted {
        /// Where the tree goes.
        to: NodeRef,
        /// The root, when it decided to go; absent when the owner asked it to.
        by: Option<SessionRef>,
        /// The command that changes the holder.
        command: CommandId,
    },
    /// The root did not get where it was to go, and its tree is where it was.
    RoamFailed {
        /// Where the tree was, and still is.
        from: NodeRef,
        /// Where it was to go.
        to: NodeRef,
        /// The root, when it decided to go; absent when the owner asked it to.
        by: Option<SessionRef>,
        /// What kept it.
        failure: RoamFailure,
    },
    /// The Session goes on at another node than the entries before this were written at.
    HolderChanged {
        /// The node they were written at.
        from: NodeRef,
        /// The node the Session is on from here on.
        to: NodeRef,
        /// Why the tree is there now.
        cause: ArrivalCause,
        /// Where the Session works there.
        working_dir: crate::WorkingDir,
    },
}

/// Who runs a call: the node its Session is on as it starts, or another that is asked to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Executor {
    /// The node the Session is on, with this code.
    Local {
        /// The code the call runs.
        code: ToolCode,
    },
    /// Another node, which alone knows the code it runs.
    Remote {
        /// The node, by the name it had.
        node: NodeRef,
    },
}

/// What the Session itself did for a call, which it decided as it settled the call.
///
/// What the tool handed over, such as a file to send or a command it left running, is in the
/// [`StoredOutcome`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CallAction {
    /// It gave a child Session a message.
    Delegated(Delegated),
    /// It changed the Session's own schedules.
    Schedule(ScheduleChange),
    /// It decided to go to another node, where the root takes its tree after the Round.
    Roam {
        /// The node to go to.
        to: NodeRef,
    },
}

/// Child Session delegation committed with a `session_send` settlement.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Delegated {
    /// The child the message went to.
    pub target: DelegationTarget,
    /// Event accepted into the child Session's Inbox.
    pub event: crate::EventId,
}

/// The child Session a delegation addressed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DelegationTarget {
    /// A child that already existed.
    Existing(crate::SessionRef),
    /// A child this call created, by its creation record; the parent's Log is the authority over
    /// its children's names, and the child's row starts from this record.
    Created(crate::Creation),
}

impl DelegationTarget {
    /// The child's identity and full name.
    pub fn session(&self) -> crate::SessionRef {
        match self {
            Self::Existing(session) => session.clone(),
            Self::Created(creation) => crate::SessionRef {
                id: creation.id,
                name: creation.name.clone(),
            },
        }
    }
}

/// Why this Round stopped.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RoundEnd {
    /// A reply without tool calls was recorded.
    Replied,
    /// The reply ended with `reply_skip` and stays in the Log as a note.
    ReplySkipped,
    /// All proposed tool calls have durable outcomes.
    ToolsSettled,
    /// It was cut off: Enco restarted, or another node took the tree over.
    Interrupted,
    /// Cancellation was requested and work has stopped.
    Cancelled,
    /// The operation stopped with a known failure.
    Failed {
        /// Classification and details of the failure.
        failure: Failure,
        /// The active configuration and plugin code when this Round failed.
        active: crate::ActiveCode,
    },
}

/// Why this Run stopped.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RunEnd {
    /// The operation completed normally.
    Completed,
    /// The Run exhausted its Round allowance.
    BudgetExhausted,
    /// It was cut off as Enco restarted or the tree went to another node, and the work waits until
    /// someone has the Session go on.
    Interrupted,
    /// It was cut off in the same way, and another Run follows at once, for an input that waited or
    /// that the Session left itself.
    Continued,
    /// Cancellation was requested and work has stopped.
    Cancelled,
    /// The owner went back in the conversation, which stopped it.
    Backtracked,
    /// A halt of this Session or an ancestor stopped it.
    Halted,
    /// The operation stopped with a known failure.
    Failed {
        /// Classification and details of the failure.
        failure: Failure,
    },
}

impl RunEnd {
    /// Whether it is handed over instead of a reply, and so answers the inputs that the Run took.
    ///
    /// A Run that completed has answered them itself, and one that another follows still owes them
    /// an answer.
    pub fn answers(&self) -> bool {
        match self {
            Self::Completed | Self::Continued => false,
            Self::BudgetExhausted
            | Self::Interrupted
            | Self::Cancelled
            | Self::Backtracked
            | Self::Halted
            | Self::Failed { .. } => true,
        }
    }
}

/// How the Run ended, as the owner reads it after "Run"; where the work stopped and no one meant it
/// to, with what they can do.
impl fmt::Display for RunEnd {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Completed => f.write_str("completed"),
            Self::BudgetExhausted => {
                f.write_str("reached its Round limit; say so if it is to go on")
            }
            Self::Interrupted => {
                f.write_str("interrupted before it was done; say so if it is to go on")
            }
            Self::Continued => f.write_str("interrupted; the work goes on in the next one"),
            Self::Cancelled => f.write_str("cancelled"),
            Self::Backtracked => f.write_str("stopped to go back in the conversation"),
            Self::Halted => f.write_str("halted"),
            Self::Failed { failure } => write!(f, "failed: {}", failure.message),
        }
    }
}

impl EntryBody {
    /// Whether the Log ends with this fact: the Session took the halt of its archive, and nothing
    /// is appended after that.
    pub fn ends_log(&self) -> bool {
        matches!(self, Self::EventConsumed { event } if event.is_archive_halt())
    }

    /// Whether the conversation can go back to this fact: to any but a command and what says where
    /// the Session is, which are neither a message nor part of a Round.
    pub fn can_be_gone_back_to(&self) -> bool {
        match self {
            Self::EventConsumed { event } => !event.body.is_command(),
            Self::RoamStarted { .. } | Self::RoamFailed { .. } | Self::HolderChanged { .. } => {
                false
            }
            _ => true,
        }
    }

    /// The plan this fact names by its address, that of an Attempt's request.
    pub fn plan(&self) -> Option<ContentHash> {
        match self {
            Self::AttemptStarted { plan, .. } => Some(*plan),
            _ => None,
        }
    }

    /// The recorded blobs this fact names, which the Session's next steps may read.
    ///
    /// They are those of a consumed input, and the complete result, the images and the outgoing
    /// file of a settled call.
    pub fn blobs(&self) -> Vec<ContentHash> {
        match self {
            Self::EventConsumed { event } => event.blobs(),
            Self::ToolCallSettled { result, .. } => result.blobs(),
            _ => Vec::new(),
        }
    }

    /// The input this fact records as consumed, if it records one.
    pub fn consumed(&self) -> Option<&Event> {
        match self {
            Self::EventConsumed { event } => Some(event),
            _ => None,
        }
    }

    /// The node where the Session goes on from this entry, when it was taken over there.
    ///
    /// Whoever was reading the Log before it knows then that no Run goes on: one that was open is
    /// recorded as interrupted before this, and one whose end the Log does not have started only at
    /// the node the tree was taken over from.
    pub fn taken_over_at(&self) -> Option<&NodeRef> {
        match self {
            Self::HolderChanged {
                to,
                cause: ArrivalCause::Takeover { .. },
                ..
            } => Some(to),
            _ => None,
        }
    }

    /// The node this fact introduces, if it introduces one.
    pub fn introduced(&self) -> Option<&NodeRef> {
        match self {
            Self::NodeIntroduced { introduction } => Some(&introduction.description.node),
            _ => None,
        }
    }

    /// The schedule this fact creates, if it creates one.
    pub fn created_schedule(&self) -> Option<ScheduleId> {
        match self {
            Self::ToolCallSettled {
                action: Some(CallAction::Schedule(ScheduleChange::Created { id, .. })),
                ..
            } => Some(*id),
            _ => None,
        }
    }

    /// The child Session this fact creates: the creation record of a delegation that made it.
    ///
    /// The child's row starts from this record, both when the parent commits it and when the
    /// rows are rebuilt from the facts.
    pub fn created_child(&self) -> Option<&crate::Creation> {
        match self {
            Self::ToolCallSettled {
                action:
                    Some(CallAction::Delegated(Delegated {
                        target: DelegationTarget::Created(creation),
                        ..
                    })),
                ..
            } => Some(creation),
            _ => None,
        }
    }

    /// Resolve a durable entry's model-facing form using its recorded associations.
    /// This mapping is part of the persistent format, not composer policy.
    pub fn canonical_message(
        &self,
        purpose: Option<AttemptPurpose>,
        call: Option<&ToolCall>,
    ) -> Option<Message> {
        match self {
            Self::EventConsumed { event } if !event.body.leaves_inputs() => {
                Some(event.canonical_message())
            }
            // An unusable reply stays in the Log but is not part of the conversation.
            Self::AttemptSettled {
                result: result @ AttemptResult::Completed { message, .. },
                ..
            } if purpose == Some(AttemptPurpose::Reply)
                && result.failure(AttemptPurpose::Reply).is_none() =>
            {
                Some(message.clone())
            }
            Self::ToolCallSettled {
                call: id, result, ..
            } => call.map(|call| Message {
                role: Role::Tool,
                parts: std::iter::once(Part::ToolResult(ToolResult {
                    call: *id,
                    provider_id: call.provider_id.clone(),
                    content: result.content.clone(),
                    is_error: !matches!(result.outcome, Settlement::Ok),
                }))
                .chain(result.images.iter().cloned().map(Part::Image))
                .collect(),
            }),
            // The composer narrates where the Session was and is, and what a node is like.
            Self::NodeIntroduced { .. } | Self::RoamFailed { .. } | Self::HolderChanged { .. } => {
                Some(Message {
                    role: Role::User,
                    parts: vec![],
                })
            }
            _ => None,
        }
    }
}
