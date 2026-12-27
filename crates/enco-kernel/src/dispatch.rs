//! Carrying out the calls of a reply: which may start, where each runs, and what each settles with.
mod children;
mod delegation;
mod introductions;
mod local;
mod prepare;
mod remote;
mod roam;
mod schedule;
mod settle;
use delegation::DelegationRequest;
use local::ParseContext;
use prepare::{Prepared, Proposed, Reply, disclosed, prepare};
use schedule::ScheduleRequest;

use crate::{
    builtin::KernelTool,
    open_run::OpenRun,
    outcome,
    round::RoundError,
    session::{ActorStop, SessionActor, SessionDeps},
    snapshot::{Handler, Snapshot, SnapshotTool},
    *,
};
use enco_core::*;
use serde_json::{Map, Value};
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

impl SessionActor {
    /// The actor alone orders calls and records their facts; workers only return outcomes.
    ///
    /// Every call is prepared before any of them runs, and one to a node that `plan` does not
    /// introduce is refused then: the node introduces itself instead. As the turn of a call comes,
    /// only what may have changed since is checked.
    ///
    /// The introductions are recorded last: nothing may come between a reply and the results of its
    /// calls.
    ///
    /// `timezone` is the one the Round sampled with its configuration.
    pub(crate) async fn dispatch(
        &mut self,
        round: RoundId,
        snapshot: &Snapshot,
        plan: &ContextPlan,
        calls: &[&ToolCall],
        timezone: Tz,
        token: &CancellationToken,
    ) -> Result<(), RoundError> {
        let reply = Reply {
            calls: calls.len(),
            awaited: unanswered_input(self.tail.entries()).is_some(),
        };
        let proposed = calls.iter().map(|call| Proposed {
            id: call.id,
            prepared: prepare(snapshot, plan, reply, call),
        });
        let mut calls: Vec<_> = proposed.collect();
        let introduced = self.ask_for_introductions(plan, &mut calls, token).await;
        let mut remaining = calls.as_slice();
        while !remaining.is_empty() {
            let read_only = remaining.iter().take_while(|call| call.read_only());
            let (batch, rest) = remaining.split_at(read_only.count().max(1));
            let batch = Batch {
                round,
                snapshot,
                calls: batch,
                timezone,
            };
            self.dispatch_batch(&batch, token).await?;
            remaining = rest;
        }
        if !introduced.is_empty() {
            self.commit(introduced, None).await?;
        }
        Ok(())
    }

    async fn dispatch_batch(
        &mut self,
        batch: &Batch<'_>,
        token: &CancellationToken,
    ) -> Result<(), RoundError> {
        let Batch { round, calls, .. } = *batch;
        // The plugins as they stand now: a failure in an earlier batch of this Round counts.
        let view = self.deps.registry.view();
        let mut ready = Vec::new();
        let mut ran = Vec::new();
        for (index, call) in calls.iter().enumerate() {
            match call.admit(token, &view.exports) {
                Ok(prepared) => ready.push((index, prepared)),
                Err(failure) => {
                    let refused = Returned::Outcome(Outcome::Failed { failure });
                    ran.push((index, refused.into()));
                }
            }
        }
        let starts: Vec<_> = ready
            .iter()
            .map(|(index, prepared)| EntryBody::ToolCallStarted {
                round,
                call: calls[*index].id,
                tool: prepared.tool.spec.name.clone(),
                executor: prepared.executor.clone(),
                effect: prepared.tool.spec.effect,
            })
            .collect();
        if !starts.is_empty() {
            self.commit(starts, None).await?;
        }
        ran.extend(self.run_calls(batch, ready, token).await?);
        ran.sort_unstable_by_key(|(index, _)| *index);
        for (index, Ran { returned, verdict }) in ran {
            self.settle(calls[index].id, returned).await?;
            if let Some((code, verdict)) = verdict {
                self.deps
                    .registry
                    .report(&code, verdict, Some(self.session.id))
                    .await?;
            }
        }
        Ok(())
    }

    /// Run the calls of `batch` that are `ready` side by side, each where it is to run, and return
    /// what came of each once all have ended.
    async fn run_calls(
        &self,
        batch: &Batch<'_>,
        ready: Vec<(usize, &Prepared<'_>)>,
        token: &CancellationToken,
    ) -> Result<Vec<(usize, Ran)>, RoundError> {
        let batch_cancel = token.child_token();
        let parsing = ParseContext {
            now: self.deps.clock.now(),
            timezone: batch.timezone,
            other_nodes: batch.snapshot.other_nodes.clone(),
        };
        let mut tasks = tokio::task::JoinSet::new();
        for (index, prepared) in ready {
            let &Prepared {
                tool,
                ref arguments,
                ref executor,
            } = prepared;
            let deps = self.deps.clone();
            let session = self.session.reference();
            let call = batch.calls[index].id;
            let cancel = batch_cancel.child_token();
            match executor {
                Executor::Local { .. } => {
                    let ctx = CallContext {
                        session,
                        node: None,
                        working_dir: self.session.working_dir.clone(),
                        environment: batch.snapshot.environment.clone(),
                        call,
                        cancel,
                        result_budget: limits::TOOL_RESULT_INLINE_BYTES,
                    };
                    let running =
                        local::run(deps, tool.clone(), arguments.clone(), ctx, parsing.clone());
                    tasks.spawn(async move { (index, Ok(running.await)) });
                }
                Executor::Remote { node } => {
                    let call = RemoteCall {
                        root: self.session.root,
                        hold: self.tree.epoch,
                        session,
                        call,
                        tool: tool.spec.name.clone(),
                        arguments: arguments.clone(),
                    };
                    let running = remote::run(deps, node.clone(), call, tool.spec.effect, cancel);
                    tasks.spawn(async move { (index, running.await) });
                }
            }
        }
        let mut ran = Vec::new();
        let mut stopped = None;
        while let Some(ended) = tasks.join_next().await {
            let failed: ActorStop = match ended {
                Ok((index, Ok(came_to))) => {
                    ran.push((index, came_to));
                    continue;
                }
                Ok((_, Err(error))) => error.into(),
                Err(error) => KernelError::TaskFailed(format!("tool batch: {error}")).into(),
            };
            batch_cancel.cancel();
            stopped = Some(failed);
        }
        match stopped {
            Some(failed) => Err(RoundError::Stopped(failed)),
            None => Ok(ran),
        }
    }

    /// How a Round ends once its calls are settled: a `reply_skip` that settled ok as the reply's
    /// only call leaves the reply unsent.
    pub(crate) fn round_end(
        &self,
        snapshot: &Snapshot,
        plan: &ContextPlan,
        calls: &[&ToolCall],
    ) -> RoundEnd {
        match calls {
            [] => RoundEnd::Replied,
            [call]
                if disclosed(snapshot, plan, call).is_some_and(|tool| {
                    matches!(tool.handler, Handler::Kernel(KernelTool::ReplySkip))
                }) && self.settled_ok(call.id) =>
            {
                RoundEnd::ReplySkipped
            }
            _ => RoundEnd::ToolsSettled,
        }
    }

    /// Whether `call`, proposed in this Round, settled successfully.
    fn settled_ok(&self, call: CallId) -> bool {
        let run = OpenRun::find(self.tail.entries());
        let round = run.map(|run| run.latest_round.entries).unwrap_or_default();
        round.iter().any(|entry| {
            matches!(
                entry.body,
                EntryBody::ToolCallSettled { call: settled, result: StoredOutcome { outcome: Settlement::Ok, .. }, .. }
                    if settled == call
            )
        })
    }
}

/// Calls of a reply that start together, with what they share.
#[derive(Clone, Copy)]
struct Batch<'a> {
    round: RoundId,
    snapshot: &'a Snapshot,
    calls: &'a [Proposed<'a>],
    timezone: Tz,
}

/// What running a call came to.
struct Ran {
    returned: Returned,
    /// Whether the plugin's code that ran did what it should; none when no plugin's did.
    verdict: Option<(CodeRef, Verdict)>,
}

/// What a call returned: an outcome, or what the actor is to decide as it settles the call.
enum Returned {
    /// An outcome made on this node, which stores its content with the settlement.
    Outcome(Outcome),
    /// What another node ran came to; its content is in this node's store.
    Stored(StoredOutcome),
    /// A message to a child, checked and delivered with the settlement.
    Delegation(DelegationRequest),
    /// A scheduling call, answered with the settlement and recording any change with it.
    Schedule(ScheduleRequest),
    /// A decision to go to another node, recorded with the settlement.
    Roam(roam::Decided),
}

impl From<Returned> for Ran {
    /// Only plugin code is on trial, so no other brings a verdict.
    fn from(returned: Returned) -> Self {
        Self {
            returned,
            verdict: None,
        }
    }
}
