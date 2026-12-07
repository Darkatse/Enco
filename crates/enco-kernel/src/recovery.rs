//! Closing a Run the process stopped in the middle of, from what its Log recorded.
use crate::RegistrationDecision;
use crate::dispatch::render_text;
use enco_core::*;
use std::collections::{BTreeMap, HashMap, HashSet};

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
    /// The calls of its reply that were not settled, in the reply's order, each with the effect
    /// it started with; none for a call that was never dispatched.
    calls: Vec<(CallId, Option<Effect>)>,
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

    /// The unsettled calls that started with an effect: each may have handed the control plane a
    /// command before the process stopped.
    pub fn effects(&self) -> impl Iterator<Item = CallId> {
        self.round
            .iter()
            .flat_map(|round| &round.calls)
            .filter(|(_, effect)| effect.is_some_and(|effect| effect != Effect::ReadOnly))
            .map(|(call, _)| *call)
    }

    /// The entries that close the Run.
    ///
    /// `decided` holds, for each call of [`Interrupted::effects`] whose registration the control
    /// plane decided, that decision; the call is settled as the decision says. Any other call
    /// that started with an effect is settled as unknown.
    pub fn close(self, decided: &BTreeMap<CallId, RegistrationDecision>) -> Vec<EntryBody> {
        let mut result = Vec::new();
        if let Some(open) = self.round {
            result.extend(
                open.attempts
                    .into_iter()
                    .map(|attempt| EntryBody::AttemptSettled {
                        attempt,
                        result: AttemptResult::Failed {
                            failure: interrupted(true),
                        },
                        origin: None,
                    }),
            );
            for (call, effect) in open.calls {
                let outcome = outcome(effect, decided.get(&call));
                result.push(EntryBody::ToolCallSettled {
                    call,
                    outcome: Settlement::from(&outcome),
                    content: render_text(&outcome),
                    full: None,
                    images: vec![],
                    outgoing: None,
                    delegated: None,
                    schedule: None,
                });
            }
            result.push(EntryBody::RoundEnded {
                round: open.round,
                end: RoundEnd::Interrupted,
            });
        }
        result.push(EntryBody::RunEnded {
            run: self.run,
            end: RunEnd::Interrupted,
        });
        result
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
        let mut reply = vec![];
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
                        reply = message.tool_calls().map(|call| call.id).collect();
                    }
                }
                EntryBody::ToolCallStarted { call, effect, .. } => {
                    started_calls.insert(*call, *effect);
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
                .filter(|call| !settled_calls.contains(call))
                .map(|call| (call, started_calls.get(&call).copied()))
                .collect(),
        })
    }
}

/// How an unsettled call is settled, from the effect it started with and how the control plane
/// decided the registration it offered, when it decided one.
fn outcome(effect: Option<Effect>, decided: Option<&RegistrationDecision>) -> Outcome {
    match (decided, effect) {
        (Some(RegistrationDecision::Accepted { registration }), _) => Outcome::Ok {
            value: format!(
                "The process stopped before this call's result was recorded. The change it \
                 registered was accepted as registration {registration}."
            )
            .into(),
            images: vec![],
            outgoing: None,
        },
        (Some(RegistrationDecision::NotNext), _) => Outcome::Failed {
            failure: Failure {
                code: code::PLUGIN_REJECTED.into(),
                message: "the process stopped before this call's result was recorded; the \
                          change it offered was not registered, because another change was \
                          registered first"
                    .into(),
                retryable: false,
            },
        },
        (None, Some(Effect::ReadOnly)) => Outcome::Failed {
            failure: interrupted(true),
        },
        (None, Some(_)) => Outcome::Unknown {
            failure: interrupted(false),
        },
        (None, None) => Outcome::Failed {
            failure: Failure {
                code: code::NOT_DISPATCHED.into(),
                message: "not executed: the process stopped before this call was dispatched".into(),
                retryable: false,
            },
        },
    }
}

fn interrupted(retryable: bool) -> Failure {
    Failure {
        code: code::INTERRUPTED.into(),
        message: "process stopped before this operation was settled".into(),
        retryable,
    }
}
