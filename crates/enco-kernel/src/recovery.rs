//! Closing a Run the process stopped in the middle of, from what its Log recorded and what its
//! tools know of the calls it was in the middle of.
use crate::{
    StoreError,
    dispatch::arguments,
    session::SessionActor,
    snapshot::{Handler, Snapshot},
};
use enco_core::*;
use std::collections::{HashMap, HashSet};

/// A Run the process stopped in the middle of.
#[derive(Debug)]
pub(crate) struct Interrupted {
    run: RunId,
    /// Its last Round, when that had not ended.
    round: Option<OpenRound>,
}

/// A Round that started and did not end.
#[derive(Debug)]
struct OpenRound {
    round: RoundId,
    /// Attempts that started and were not settled, in Log order.
    attempts: Vec<AttemptId>,
    /// The calls of its reply that were not settled, in the reply's order, each with what
    /// started; none for a call that was never dispatched.
    calls: Vec<(ToolCall, Option<Started>)>,
}

/// The tool that started on a call, with the effect it started with.
#[derive(Debug)]
struct Started {
    capability: CapabilityId,
    effect: Effect,
}

impl Interrupted {
    /// The Run at the end of `entries`, when it started and did not end.
    pub fn find(entries: &[Entry]) -> Option<Self> {
        let tail = crate::round::run_entries(entries);
        let &EntryBody::RunStarted { run } = tail.first().map(|entry| &entry.body)? else {
            return None;
        };
        let ended = tail.iter().any(|entry| {
            matches!(
                entry.body,
                EntryBody::RunEnded { run: ended_run, .. } if ended_run == run
            )
        });
        if ended {
            return None;
        }
        let round = tail
            .iter()
            .enumerate()
            .rev()
            .find_map(|(index, entry)| match entry.body {
                EntryBody::RoundStarted { round, .. } => Some((index, round)),
                _ => None,
            })
            .and_then(|(index, round)| OpenRound::read(&tail[index..], round));
        Some(Self { run, round })
    }
}

impl SessionActor {
    /// Close the Run the process stopped in the middle of, in one commit; nothing is run again.
    pub(crate) async fn close_run(&mut self, interrupted: Interrupted) -> Result<(), StoreError> {
        let mut entries = Vec::new();
        if let Some(open) = interrupted.round {
            for attempt in open.attempts {
                entries.push(EntryBody::AttemptSettled {
                    attempt,
                    result: AttemptResult::Failed {
                        failure: interruption(true),
                    },
                    origin: None,
                });
            }
            for (call, started) in open.calls {
                let outcome = interrupted_outcome(&self.deps.snapshot, &call, started).await;
                entries.push(self.tool_call_settled(call.id, outcome, None, None).await?);
            }
            entries.push(EntryBody::RoundEnded {
                round: open.round,
                end: RoundEnd::Interrupted,
            });
        }
        entries.push(EntryBody::RunEnded {
            run: interrupted.run,
            end: RunEnd::Interrupted,
        });
        self.commit(entries, None).await
    }
}

impl OpenRound {
    /// The Round `entries` begin with, when it did not end.
    fn read(entries: &[Entry], round: RoundId) -> Option<Self> {
        let ended = entries.iter().any(|entry| {
            matches!(
                entry.body,
                EntryBody::RoundEnded { round: ended_round, .. } if ended_round == round
            )
        });
        if ended {
            return None;
        }
        let mut purposes = HashMap::new();
        let mut settled_attempts = HashSet::new();
        let mut started_calls = HashMap::new();
        let mut settled_calls = HashSet::new();
        let mut reply: Vec<ToolCall> = vec![];
        for entry in entries {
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
        Some(Self {
            round,
            // Log order, not the order a hash map iterates in.
            attempts: entries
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
        })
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
