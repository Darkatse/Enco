//! What an actor writes as it starts, to go on from where its Session's Log stops.
//!
//! It is the end of a Run that was cut off, that the Session is on another node now, or that the
//! root did not leave.
use crate::{
    Arrival, StoreError,
    dispatch::arguments,
    open_run::OpenRun,
    session::{ActorStop, NotBegun, SessionActor},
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
    /// Write what the Log lacks for the Session to go on, in one commit; nothing is run again.
    ///
    /// Enco restarted, or the tree came from another node with its root. A Round that has no end
    /// was cut off, on this node or the other: what it left unsettled is settled as far as it is
    /// known, and its Run ends. One between two Rounds ends as well when Enco restarted, and goes
    /// on when the tree came here. That the Session is on another node now is written after that:
    /// nothing may come between a call and its result.
    pub(crate) async fn go_on(&mut self) -> Result<(), ActorStop> {
        let arrival = self.deps.store.arrival(self.session.id).await?;
        let stayed = match (&arrival, self.unsettled_roam()) {
            (None, Some(roam)) => self.settle_interrupted_roam(roam).await?,
            // The Log of a root that got here ends with its leaving as well.
            (Some(_), _) | (None, None) => None,
        };
        let _working = match self.tree.begin().await {
            Ok(working) => working,
            Err(NotBegun::HoldEnded) => return Ok(()),
            Err(NotBegun::InDoubt(doubt)) => return Err(doubt.into()),
        };
        let mut entries = self.closing_entries(arrival.is_some()).await?;
        entries.extend(arrival.map(|arrival| self.holder_changed(arrival)));
        entries.extend(stayed);
        if !entries.is_empty() {
            self.commit(entries, None).await?;
        }
        Ok(())
    }

    /// The entries that close the open Run, if it cannot go on; `arrived` says that the tree came
    /// here since the Log was last written.
    async fn closing_entries(&self, arrived: bool) -> Result<Vec<EntryBody>, StoreError> {
        let mut entries = Vec::new();
        let Some(run) = OpenRun::find(self.tail.entries()) else {
            return Ok(entries);
        };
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
                entries.push(self.tool_call_settled(call.id, outcome, None).await?);
            }
            entries.push(EntryBody::RoundEnded {
                round: run.latest_round.id,
                end: RoundEnd::Interrupted,
            });
        } else if arrived {
            return Ok(entries);
        }
        entries.push(EntryBody::RunEnded {
            run: run.id,
            end: RunEnd::Interrupted,
        });
        Ok(entries)
    }

    /// The entry that says that the Session is on this node from here on, as `arrival` tells.
    ///
    /// A working directory on another node is of no use here, so the Session starts in this node's
    /// own.
    fn holder_changed(&self, Arrival { from, cause }: Arrival) -> EntryBody {
        let here = self.deps.store.node();
        let working_dir = Some(self.session.working_dir.clone())
            .filter(|working_dir| working_dir.node == here.id)
            .unwrap_or_else(|| self.deps.store.default_working_dir());
        EntryBody::HolderChanged {
            from,
            to: here,
            cause,
            working_dir,
        }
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
