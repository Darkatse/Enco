//! Closing a Run the process stopped in the middle of, from what its Log recorded and what its
//! tools know of the calls it was in the middle of.
use crate::{
    StoreError,
    dispatch::arguments,
    open_run::OpenRun,
    session::SessionActor,
    snapshot::{Handler, Snapshot},
};
use enco_core::*;
use std::collections::{HashMap, HashSet};

/// What a Round that did not end left unsettled.
struct Unsettled {
    /// Attempts that started, in Log order.
    attempts: Vec<AttemptId>,
    /// Calls of its reply, in the reply's order, each with what started; none for a call that was
    /// never dispatched.
    calls: Vec<(ToolCall, Option<Started>)>,
}

/// The tool that started on a call, with the effect it started with.
struct Started {
    capability: CapabilityId,
    effect: Effect,
}

impl SessionActor {
    /// Close the Run the process stopped in the middle of, if it did, in one commit; nothing is run
    /// again.
    pub(crate) async fn close_interrupted_run(&mut self) -> Result<(), StoreError> {
        let Some(run) = OpenRun::find(self.tail.entries()) else {
            return Ok(());
        };
        let mut entries = Vec::new();
        if run.latest_round.end.is_none() {
            let Unsettled { attempts, calls } = Unsettled::of(run.latest_round.entries);
            for attempt in attempts {
                entries.push(EntryBody::AttemptSettled {
                    attempt,
                    result: AttemptResult::Failed {
                        failure: interruption(true),
                    },
                    origin: None,
                });
            }
            for (call, started) in calls {
                let outcome = interrupted_outcome(&self.deps.snapshot, &call, started).await;
                entries.push(self.tool_call_settled(call.id, outcome, None, None).await?);
            }
            entries.push(EntryBody::RoundEnded {
                round: run.latest_round.id,
                end: RoundEnd::Interrupted,
            });
        }
        entries.push(EntryBody::RunEnded {
            run: run.id,
            end: RunEnd::Interrupted,
        });
        self.commit(entries, None).await
    }
}

impl Unsettled {
    /// What `round`, the entries of a Round, started and did not settle.
    fn of(round: &[Entry]) -> Self {
        let mut purposes = HashMap::new();
        let mut settled_attempts = HashSet::new();
        let mut started_calls = HashMap::new();
        let mut settled_calls = HashSet::new();
        let mut reply: Vec<ToolCall> = vec![];
        for entry in round {
            match &entry.body {
                EntryBody::AttemptStarted {
                    attempt, purpose, ..
                } => {
                    purposes.insert(*attempt, *purpose);
                }
                EntryBody::AttemptSettled {
                    attempt, result, ..
                } => {
                    settled_attempts.insert(*attempt);
                    if let AttemptResult::Completed { message, .. } = result
                        && purposes.get(attempt) == Some(&AttemptPurpose::Reply)
                    {
                        reply = message.tool_calls().cloned().collect();
                    }
                }
                EntryBody::ToolCallStarted {
                    call,
                    capability,
                    effect,
                    ..
                } => {
                    let started = Started {
                        capability: capability.clone(),
                        effect: *effect,
                    };
                    started_calls.insert(*call, started);
                }
                EntryBody::ToolCallSettled { call, .. } => {
                    settled_calls.insert(*call);
                }
                _ => {}
            }
        }
        Self {
            // Log order, not the order a hash map iterates in.
            attempts: round
                .iter()
                .filter_map(|entry| match entry.body {
                    EntryBody::AttemptStarted { attempt, .. }
                        if !settled_attempts.contains(&attempt) =>
                    {
                        Some(attempt)
                    }
                    _ => None,
                })
                .collect(),
            calls: reply
                .into_iter()
                .filter(|call| !settled_calls.contains(&call.id))
                .map(|call| {
                    let started = started_calls.remove(&call.id);
                    (call, started)
                })
                .collect(),
        }
    }
}

/// What `call` is settled with: what its tool knows it came to, and otherwise what the effect it
/// started with leaves possible.
async fn interrupted_outcome(
    snapshot: &Snapshot,
    call: &ToolCall,
    started: Option<Started>,
) -> Outcome {
    let Some(Started { capability, effect }) = started else {
        return Outcome::Failed {
            failure: Failure {
                code: code::NOT_DISPATCHED.into(),
                message: "not executed: the process stopped before this call was dispatched".into(),
                retryable: false,
            },
        };
    };
    if effect == Effect::ReadOnly {
        return Outcome::Failed {
            failure: interruption(true),
        };
    }
    let tool = snapshot.tools.iter().find(|tool| tool.id == capability);
    if let Some(tool) = tool
        && let Handler::Host(handler) = &tool.handler
        && let Ok(args) = arguments(&tool.spec, call)
        && let Some(known) = handler.interrupted_call(call.id, args).await
    {
        return known;
    }
    Outcome::Unknown {
        failure: interruption(false),
    }
}

fn interruption(retryable: bool) -> Failure {
    Failure {
        code: code::INTERRUPTED.into(),
        message: "process stopped before this operation was settled".into(),
        retryable,
    }
}
