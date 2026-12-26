//! What an actor writes as it starts, to go on from where its Session's Log stops.
//!
//! It is the end of a Run that was cut off, that the Session is on another node now, or that the
//! root did not leave. A start that is not in the Log was not made, for it is recorded before it is
//! made; only where the tree was taken over may the record have been left behind.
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
    /// The plan its reply answered, which disclosed the tools of the calls; none without a reply.
    plan: Option<ContentHash>,
    /// Calls of its reply, in the reply's order, each with the effect it started with; none for a
    /// call whose start is not recorded.
    calls: Vec<(ToolCall, Option<Effect>)>,
}

impl SessionActor {
    /// Write what the Log lacks for the Session to go on, in one commit; nothing is run again.
    ///
    /// Enco restarted, or the tree came from another node: its root went here, or this node took it
    /// over. A Round that has no end was cut off, on this node or the other: what it left unsettled
    /// is settled as far as it is known, and its Run ends. One between two Rounds goes on when the
    /// root went here, and ends otherwise. That the Session is on another node now is written after
    /// that: nothing may come between a call and its result.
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
        let cause = arrival.as_ref().map(|arrival| &arrival.cause);
        let mut entries = self.closing_entries(cause).await?;
        entries.extend(arrival.map(|arrival| self.holder_changed(arrival)));
        entries.extend(stayed);
        if !entries.is_empty() {
            self.commit(entries, None).await?;
        }
        Ok(())
    }

    /// The entries that close the open Run, if it cannot go on; `cause` is why the tree came here
    /// since the Log was last written, if it did.
    async fn closing_entries(
        &self,
        cause: Option<&ArrivalCause>,
    ) -> Result<Vec<EntryBody>, StoreError> {
        let taken_over = matches!(cause, Some(ArrivalCause::Takeover { .. }));
        let mut entries = Vec::new();
        let Some(run) = OpenRun::find(self.tail.entries()) else {
            return Ok(entries);
        };
        if run.latest_round.end.is_none() {
            let Unsettled {
                attempts,
                plan,
                calls,
            } = Unsettled::of(run.latest_round.entries);
            // Where the tree was taken over, a call may have started without a record of it here.
            let may_have_started = match plan {
                Some(plan) if taken_over => Some(self.deps.store.plan(&plan).await?),
                _ => None,
            };
            for attempt in attempts {
                entries.push(EntryBody::AttemptSettled {
                    attempt,
                    result: AttemptResult::Failed {
                        failure: interruption(CUT_OFF, true),
                    },
                    origin: None,
                });
            }
            for (call, started) in calls {
                let unseen = || {
                    let (_, tool) = may_have_started.as_ref()?.disclosed(&call.name)?;
                    Some((tool.effect, UNSEEN))
                };
                let started = started.map(|effect| (effect, CUT_OFF)).or_else(unseen);
                let outcome = interrupted_outcome(&self.deps.snapshot, &call, started).await;
                entries.push(self.tool_call_settled(call.id, outcome, None).await?);
            }
            entries.push(EntryBody::RoundEnded {
                round: run.latest_round.id,
                end: RoundEnd::Interrupted,
            });
        } else if let Some(ArrivalCause::Roam { .. }) = cause {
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
        // The plans of the Attempts at a reply.
        let mut plans = HashMap::new();
        let mut settled_attempts = HashSet::new();
        let mut started_calls = HashMap::new();
        let mut settled_calls = HashSet::new();
        let mut reply = None;
        for entry in round {
            match &entry.body {
                EntryBody::AttemptStarted {
                    attempt,
                    purpose: AttemptPurpose::Reply,
                    plan,
                    ..
                } => {
                    plans.insert(*attempt, *plan);
                }
                EntryBody::AttemptSettled {
                    attempt, result, ..
                } => {
                    settled_attempts.insert(*attempt);
                    if let AttemptResult::Completed { message, .. } = result
                        && let Some(plan) = plans.get(attempt)
                    {
                        reply = Some((*plan, message));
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
        let (plan, message) = reply.unzip();
        let calls = message.into_iter().flat_map(Message::tool_calls);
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
            plan,
            calls: calls
                .filter(|call| !settled_calls.contains(&call.id))
                .map(|call| (call.clone(), started_calls.remove(&call.id)))
                .collect(),
        }
    }
}

/// What `call` is settled with: what its tool here knows it came to, and otherwise what its effect
/// leaves possible.
///
/// `started` is that effect, with what is said of a call whose outcome nothing tells; none for a
/// call that did not start.
async fn interrupted_outcome(
    snapshot: &Snapshot,
    call: &ToolCall,
    started: Option<(Effect, &str)>,
) -> Outcome {
    let Some((effect, message)) = started else {
        return Outcome::Failed {
            failure: Failure {
                code: code::NOT_DISPATCHED.into(),
                message: "not executed: your work was interrupted before this call started".into(),
                retryable: false,
            },
        };
    };
    if effect == Effect::ReadOnly {
        return Outcome::Failed {
            failure: interruption(message, true),
        };
    }
    // By name, for on another node the tool had an ID of that node. The one here answers from the
    // records there are here.
    let mut tools = snapshot.tools.iter();
    if let Some(tool) = tools.find(|tool| tool.spec.name == call.name)
        && let Handler::Host(handler) = &tool.handler
        && let Ok(args) = arguments(&tool.spec, call)
        && let Some(known) = handler.interrupted_call(call.id, args).await
    {
        return known;
    }
    Outcome::Unknown {
        failure: interruption(message, false),
    }
}

/// Of what started and has no result.
const CUT_OFF: &str = "interrupted before its outcome was recorded";
/// Of what may have started at the node the tree was taken over from.
const UNSEEN: &str = "it is not known whether this call started: nothing more had arrived from the machine it was to run on";

fn interruption(message: &str, retryable: bool) -> Failure {
    Failure {
        code: code::INTERRUPTED.into(),
        message: message.into(),
        retryable,
    }
}
