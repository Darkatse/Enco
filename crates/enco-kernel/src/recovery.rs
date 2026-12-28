//! What an actor writes as it starts, to go on from where its Session's Log stops.
//!
//! It is the end of a Run that was cut off, that the Session is on another node now, or that the
//! root did not leave. A start that is not in the Log was not made, for it is recorded before it is
//! made; only where the tree was taken over may the record have been left behind.
use crate::{
    Arrival, SessionDelivery, SessionDeliveryKind, StoreError,
    open_run::OpenRun,
    outcome::{self, NoResult},
    session::{ActorStop, NotBegun, SessionActor},
    snapshot::Handler,
};
use enco_core::*;
use std::collections::{HashMap, HashSet};

/// What a Round that did not end left unsettled.
struct Unsettled {
    /// Attempts that started, in Log order.
    attempts: Vec<AttemptId>,
    /// The plan its reply answered, which disclosed the tools of the calls; none without a reply.
    plan: Option<ContentHash>,
    /// Calls of its reply, in the reply's order, each with how it started; none for a call whose
    /// start is not recorded.
    calls: Vec<(ToolCall, Option<Started>)>,
}

/// How a call started, as the Log has it.
struct Started {
    executor: Executor,
    effect: Effect,
}

impl SessionActor {
    /// Write what the Log lacks for the Session to go on, in one commit; nothing is run again.
    ///
    /// Enco restarted, or the tree came from another node: its root went here, or this node took it
    /// over. A Round that has no end was cut off, on this node or the other: what it left unsettled
    /// is settled as far as it is known, and its Run ends. One between two Rounds goes on when the
    /// root went here, and ends otherwise. That the Session is on another node now is written after
    /// that: nothing may come between a call and its result.
    ///
    /// When the tree is here because its node was away for too long, no one is there who would have
    /// a Session go on with what was cut off, so it leaves itself an input that says so. Where Enco
    /// restarted it does not: what was cut off may be why, and would stop it again and again.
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
        let cut_off = match cause {
            Some(cause) if !entries.is_empty() => self.cut_off(cause).await?,
            _ => None,
        };
        entries.extend(arrival.map(|arrival| self.holder_changed(arrival)));
        entries.extend(stayed);
        if entries.is_empty() {
            return Ok(());
        }
        let deliveries = cut_off.into_iter().collect();
        let outcome = self.commit_checked(entries, None, deliveries).await?;
        Ok(outcome.committed()?)
    }

    /// The input that this Session leaves itself for its work, which was cut off by `cause`; none
    /// when someone else has it go on.
    ///
    /// That is whoever took the tree over, a parent that waits for the answer and hears that there
    /// is none, or whoever wrote an input or a halt that waits already. A command that leaves the
    /// inputs as they were has it do nothing.
    async fn cut_off(&self, cause: &ArrivalCause) -> Result<Option<SessionDelivery>, StoreError> {
        let ArrivalCause::Takeover {
            holder,
            absent_since: Some(_),
            ..
        } = cause
        else {
            return Ok(None);
        };
        let answers_parent = self.delivery.destination() == Some(&ReplyDestination::Parent);
        let waiting = self.deps.store.pending(self.session.id).await?;
        if answers_parent || waiting.iter().any(|event| !event.body.leaves_inputs()) {
            return Ok(None);
        }
        Ok(Some(SessionDelivery {
            event: Event {
                id: EventId::new(),
                session: self.session.id,
                source: EventSource::Enco,
                body: EventBody::WorkCutOff { on: holder.clone() },
                received_at: self.deps.clock.now(),
            },
            kind: SessionDeliveryKind::Boundary,
        }))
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
                        // A request to a model changes nothing, as a read-only call does.
                        failure: NoResult::CutOff.failure(Effect::ReadOnly),
                    },
                    origin: None,
                });
            }
            for (call, started) in calls {
                let plan = may_have_started.as_ref();
                let unseen = plan.and_then(|plan| plan.disclosed(&call.name));
                let outcome = self.interrupted_outcome(&call, started, unseen).await;
                entries.push(EntryBody::ToolCallSettled {
                    call: call.id,
                    result: outcome::store(&self.deps, outcome).await?,
                    action: None,
                });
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

    /// What `call`, which was cut off, settles with: what its tool here knows it came to, and
    /// otherwise what its effect leaves possible.
    ///
    /// `started` is how it started, as the Log has it. `unseen` is the tool of a call that may have
    /// started without a record of it here.
    async fn interrupted_outcome(
        &self,
        call: &ToolCall,
        started: Option<Started>,
        unseen: Option<&DisclosedTool>,
    ) -> Outcome {
        let tool = self.deps.snapshot.tool(&call.name);
        let given = tool.and_then(|tool| tool.recorded_arguments(call).ok());
        let names_node = given.as_ref().is_some_and(|given| given.node.is_some());
        let (effect, no_result, by_another) = match (&started, unseen) {
            (Some(Started { executor, effect }), _) => match executor {
                Executor::Local { .. } => (*effect, NoResult::CutOff, false),
                Executor::Remote { node } => (*effect, NoResult::NoAnswer(&node.name), true),
            },
            (None, Some(tool)) => (tool.effect, NoResult::StartUnseen, names_node),
            (None, None) => {
                return Outcome::Failed {
                    failure: Failure {
                        code: code::NOT_DISPATCHED.into(),
                        message: "not executed: your work was interrupted before this call started"
                            .into(),
                        retryable: false,
                    },
                };
            }
        };
        // What another node did, that node alone can tell in full: the records here may hold half.
        let known = match (tool.map(|tool| &tool.handler), given) {
            (Some(Handler::Host(tool)), Some(given))
                if effect != Effect::ReadOnly && !by_another =>
            {
                tool.interrupted_call(call.id, given.for_tool).await
            }
            _ => None,
        };
        known.unwrap_or_else(|| no_result.outcome(effect))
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
                EntryBody::ToolCallStarted {
                    call,
                    executor,
                    effect,
                    ..
                } => {
                    let (executor, effect) = (executor.clone(), *effect);
                    started_calls.insert(*call, Started { executor, effect });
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
