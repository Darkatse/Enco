//! What the owner reads about one Session: where it stands, its children, and how much context
//! its conversation uses. Node-wide facts stay in `Kernel::status`.
use super::*;
use crate::{
    open_run::OpenRun,
    reach::{earliest, read_back},
    transcript,
};
use std::collections::HashMap;

/// One Session as its owner reads it, from its actor, its Log and the running configuration.
#[derive(Debug, Clone)]
pub struct SessionOverview {
    /// Durable Session metadata.
    pub session: SessionRecord,
    /// Number of its unarchived direct children.
    pub children: usize,
    /// How much context its current conversation uses.
    pub context: ContextUsage,
    /// Where it runs, with how it does when that is here.
    pub place: Place<RunOverview>,
    /// How the node that holds it is absent; none while it is there, or is this node.
    pub holder_absence: Option<HolderAbsence>,
}

/// How a Session this node holds runs.
#[derive(Debug, Clone)]
pub struct RunOverview {
    /// Where its next reply request goes, or why it has nowhere to go.
    pub reply: Result<ReplyModel, NoReplyModel>,
    /// Where it stands between and within Runs.
    pub state: RunState,
    /// Number of its unarchived direct children running a Run now.
    pub running_children: usize,
}

/// The first reply model of a profile that is in effect on this node, where a Session's next
/// request goes unless that model fails.
#[derive(Debug, Clone)]
pub struct ReplyModel {
    /// The endpoint's configured name.
    pub endpoint: String,
    /// The model the endpoint runs.
    pub model: String,
    /// The endpoint's context window in tokens.
    pub window: std::num::NonZeroU32,
    /// The input limit its service gave when it last turned away a request of the conversation, a
    /// reply or a summary.
    ///
    /// Present only when that limit and the output budget fall short of the configured window, so
    /// the conversation is turned away each time it grows past the limit, and no later answered
    /// request carried more input than the limit allows.
    pub service_limit: Option<u64>,
}

/// Why a Session has no reply model on this node; its next Round fails for the same reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoReplyModel {
    /// Its profile is not in the running configuration.
    UnknownProfile,
    /// The owner limits every reply model of its profile to other nodes.
    Elsewhere,
}

/// Where a Session stands between and within Runs.
#[derive(Debug, Clone)]
pub enum RunState {
    /// Its actor stopped after a storage failure.
    Stopped {
        /// Recorded failure message.
        reason: String,
    },
    /// A Run is executing.
    Running {
        /// When the Run started.
        started_at: DateTime<Utc>,
        /// The Round it is in, starting at one.
        round: usize,
    },
    /// Leaving for another node with its tree.
    Leaving {
        /// The node, by its name in the Space.
        to: NodeName,
    },
    /// Waiting for a child Run slot.
    Waiting {
        /// FIFO position, starting at one.
        position: usize,
    },
    /// Halted, by the same rule a parent uses for its children.
    Halted(Halt),
    /// Idle between Runs.
    Idle {
        /// When the latest Run ended, and how; absent before any Run has ended.
        last_run: Option<(DateTime<Utc>, RunEnd)>,
    },
}

/// How much context a Session's current conversation uses, as recorded.
#[derive(Debug, Clone)]
pub struct ContextUsage {
    /// The latest completed reply request in the conversation, if any.
    pub last_request: Option<LastRequest>,
    /// Whether a compaction request waits for the next Run.
    pub compaction_requested: bool,
}

/// The latest completed reply request in a conversation, as the service reported it.
#[derive(Debug, Clone)]
pub struct LastRequest {
    /// The model that served it.
    pub model: String,
    /// The token usage the service reported.
    pub usage: Usage,
    /// Whether a compaction was recorded after it, so its size no longer describes the
    /// conversation.
    pub compacted_since: bool,
}

impl Kernel {
    /// The owner's view of one Session.
    pub async fn session_overview(&self, id: SessionId) -> Result<SessionOverview, KernelError> {
        let session = self.session(id).await?;
        let store = self.deps.store.as_ref();
        let children = store.children(id).await?;
        let (entries, place) = match self.place(&session, store.elsewhere(id).await?) {
            Place::Here(actor) => {
                let view = self.deps.registry.view();
                let reply = first_reply_model(&view, &session.profile);
                let entries = read_back(store, id, |end| reach(end, reply.ok())).await?;
                let halted = store.child_state(id).await?.halted;
                let running =
                    |child: &&SessionRecord| self.deps.state(child) == ActorState::Running;
                let run = RunOverview {
                    reply: reply.map(|first| ReplyModel {
                        endpoint: first.endpoint.name.clone(),
                        model: first.endpoint.settings.model.clone(),
                        window: first.budget.context_tokens,
                        service_limit: service_limit(&transcript::conversation(&entries), first),
                    }),
                    state: run_state(&entries, halted, actor),
                    running_children: children.iter().filter(running).count(),
                };
                (entries, Place::Here(run))
            }
            Place::Elsewhere(elsewhere) => {
                let entries = read_back(store, id, context_usage_reach).await?;
                (entries, Place::Elsewhere(elsewhere))
            }
        };
        let conversation = transcript::conversation(&entries);
        Ok(SessionOverview {
            context: context_usage(&conversation, &store.pending(id).await?),
            children: children.len(),
            holder_absence: self.holder_absence(&session).await?,
            session,
            place,
        })
    }
}

/// The first of `profile`'s reply models that is in effect on this node, as `view` has them.
fn first_reply_model<'v>(
    view: &'v View,
    profile: &ProfileName,
) -> Result<&'v CompletionEndpoint, NoReplyModel> {
    let profiles = &view.config.kernel.profiles;
    let profile = profiles.get(profile).ok_or(NoReplyModel::UnknownProfile)?;
    let first = view.exports.candidates(&profile.reply).next();
    first.ok_or(NoReplyModel::Elsewhere)
}

/// How far back the overview of a Session here reads: what `context_usage`, `run_state` and
/// `service_limit` read.
///
/// Of a Session elsewhere, only `context_usage` reads the Log.
fn reach(entries: &[Entry], reply: Option<&CompletionEndpoint>) -> Option<LogPos> {
    let reads = [context_usage_reach(entries), run_state_reach(entries)];
    let limit = reply.map(|reply| service_limit_reach(entries, reply));
    earliest(reads.into_iter().chain(limit))
}

/// `halted` is the Session's halt as its parent would read it.
fn run_state(entries: &[Entry], halted: Option<Halt>, actor: ActorState) -> RunState {
    match actor {
        ActorState::Stopped { reason } => return RunState::Stopped { reason },
        ActorState::Leaving { to } => return RunState::Leaving { to },
        ActorState::Waiting { position } => return RunState::Waiting { position },
        // The actor may be about to start a Run; until it has, only earlier facts can be reported.
        ActorState::Running => {
            if let Some(run) = OpenRun::find(entries) {
                return RunState::Running {
                    started_at: run.started_at,
                    round: run.rounds,
                };
            }
        }
        ActorState::Idle => {}
    }
    if let Some(halt) = halted {
        return RunState::Halted(halt);
    }
    RunState::Idle {
        last_run: last_run(entries).map(|(entry, end)| (entry.at, end.clone())),
    }
}

/// How far back `run_state` reads: to the latest Run end, after which the open Run started; `None`
/// when no Run has ended.
fn run_state_reach(entries: &[Entry]) -> Option<LogPos> {
    last_run(entries).map(|(entry, _)| entry.pos)
}

fn last_run(entries: &[Entry]) -> Option<(&Entry, &RunEnd)> {
    entries.iter().rev().find_map(|entry| match &entry.body {
        EntryBody::RunEnded { end, .. } => Some((entry, end)),
        _ => None,
    })
}

fn context_usage(conversation: &[&Entry], pending: &[Event]) -> ContextUsage {
    ContextUsage {
        last_request: transcript::last_reply(conversation).map(|last| LastRequest {
            model: last.settings.model.clone(),
            usage: last.usage.clone(),
            compacted_since: conversation.iter().any(|entry| {
                entry.pos > last.settled && matches!(entry.body, EntryBody::Compacted { .. })
            }),
        }),
        compaction_requested: transcript::compaction_requested(conversation, pending),
    }
}

/// How far back `context_usage` reads the conversation of `entries`.
fn context_usage_reach(entries: &[Entry]) -> Option<LogPos> {
    let conversation = transcript::conversation(entries);
    let reads = earliest([
        transcript::last_reply_reach(&conversation),
        transcript::compaction_requested_reach(&conversation),
    ]);
    transcript::conversation_reach(entries, &conversation, reads)
}

/// The input limit the reply endpoint's service gave when it last turned a request away.
///
/// A limit is the service's, so a summary refused or answered with the same call parameters
/// counts as a reply does. Only a limit that, with the output budget, falls short of the
/// configured window counts, and only until an answered request carries more input than it.
fn service_limit(conversation: &[&Entry], reply: &CompletionEndpoint) -> Option<u64> {
    let refusal = refusal(conversation, reply)?;
    let room = refusal
        .accepted
        .saturating_add(reply.budget.max_output_tokens.get().into());
    (refusal.answered <= refusal.accepted && room < reply.budget.context_tokens.get().into())
        .then_some(refusal.accepted)
}

/// How far back `service_limit` reads the conversation of `entries`: to the latest refused request
/// that gave a limit, or all of it when the service never gave one.
fn service_limit_reach(entries: &[Entry], reply: &CompletionEndpoint) -> Option<LogPos> {
    let conversation = transcript::conversation(entries);
    let refused = refusal(&conversation, reply).map(|refusal| refusal.started);
    transcript::conversation_reach(entries, &conversation, refused)
}

/// The latest request the reply endpoint's service turned away with a limit.
struct Refusal {
    /// Where the request started.
    started: LogPos,
    /// The input limit the service gave.
    accepted: u64,
    /// The most input a later answered request carried, as the service counted it.
    answered: u64,
}

fn refusal(conversation: &[&Entry], reply: &CompletionEndpoint) -> Option<Refusal> {
    let mut settled = HashMap::new();
    let mut answered = 0;
    for entry in conversation.iter().rev() {
        match &entry.body {
            EntryBody::AttemptSettled {
                attempt, result, ..
            } => {
                settled.insert(*attempt, result);
            }
            EntryBody::AttemptStarted {
                attempt, settings, ..
            } if *settings == reply.endpoint.settings => match settled.remove(attempt) {
                Some(AttemptResult::Completed { usage, .. }) => {
                    answered = answered.max(usage.input_tokens);
                }
                Some(AttemptResult::Overflow {
                    overflow:
                        Overflow {
                            accepted: Some(accepted),
                            ..
                        },
                }) => {
                    return Some(Refusal {
                        started: entry.pos,
                        accepted: *accepted,
                        answered,
                    });
                }
                _ => {}
            },
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests;
