mod children;
mod delegation;
mod roam;
mod schedule;
mod settle;
use delegation::DelegationRequest;
use schedule::ScheduleRequest;

use crate::{
    builtin::{KernelTool, REPLY_SKIPPED},
    open_run::OpenRun,
    session::{SessionActor, SessionDeps},
    snapshot::{Handler, Snapshot, SnapshotTool},
    *,
};
use enco_core::*;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

/// What executing a call returned for the actor to settle.
enum Execution {
    /// A tool's outcome.
    Result(Outcome),
    /// A message to a child, checked and delivered with the settlement.
    Delegation(DelegationRequest),
    /// A scheduling call, answered with the settlement and recording any change with it.
    Schedule(ScheduleRequest),
    /// A decision to go to another node, recorded with the settlement.
    Roam(roam::Decided),
}

fn render_text(outcome: &Outcome) -> String {
    match outcome {
        Outcome::Ok { value, .. } => match value {
            serde_json::Value::String(s) => s.clone(),
            _ => format!("{value:#}"),
        },
        Outcome::Failed { failure } => format!("error [{}]: {}", failure.code, failure.message),
        Outcome::Unknown { failure } => format!(
            "outcome unknown [{}]: {}\nThe action may already have taken effect; check the current state before retrying.",
            failure.code, failure.message
        ),
    }
}

impl SessionActor {
    /// The actor alone orders calls and records their facts; workers only return outcomes.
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
    ) -> Result<(), crate::round::RoundError> {
        let reply = Reply {
            calls: calls.len(),
            awaited: unanswered_input(self.tail.entries()).is_some(),
        };
        let mut remaining = calls;
        while !remaining.is_empty() {
            let count = remaining
                .iter()
                .take_while(|call| {
                    disclosed(snapshot, plan, call)
                        .is_some_and(|tool| tool.spec.effect == Effect::ReadOnly)
                })
                .count()
                .max(1);
            let (batch, rest) = remaining.split_at(count);
            let batch = Batch {
                round,
                snapshot,
                plan,
                calls: batch,
                reply,
                timezone,
            };
            self.dispatch_batch(&batch, token).await?;
            remaining = rest;
        }
        Ok(())
    }

    async fn dispatch_batch(
        &mut self,
        batch: &Batch<'_>,
        token: &CancellationToken,
    ) -> Result<(), crate::round::RoundError> {
        let Batch {
            round,
            snapshot,
            plan,
            calls,
            reply,
            timezone,
        } = *batch;
        // Only for the health gate: a failure in an earlier batch of this Round counts.
        let view = self.deps.registry.view();
        let mut ready = Vec::new();
        let mut outcomes = Vec::new();
        for (index, call) in calls.iter().enumerate() {
            match prepare(snapshot, plan, call, reply, token, &view.exports) {
                Ok((tool, args)) => ready.push((index, tool, args)),
                Err(failure) => {
                    outcomes.push((index, None, Execution::Result(Outcome::Failed { failure })))
                }
            }
        }
        let starts: Vec<_> = ready
            .iter()
            .map(|(index, tool, _)| EntryBody::ToolCallStarted {
                round,
                call: calls[*index].id,
                capability: tool.id.clone(),
                code: tool.code(),
                effect: tool.spec.effect,
            })
            .collect();
        if !starts.is_empty() {
            self.commit(starts, None).await?;
        }
        let batch_cancel = token.child_token();
        let mut tasks = tokio::task::JoinSet::new();
        let parsing = ParseContext {
            now: self.deps.clock.now(),
            timezone,
        };
        for (index, tool, args) in ready {
            let ctx = CallContext {
                session: self.session.reference(),
                working_dir: self.session.working_dir.clone(),
                environment: snapshot.environment.clone(),
                call: calls[index].id,
                cancel: batch_cancel.child_token(),
                result_budget: limits::TOOL_RESULT_INLINE_BYTES,
            };
            let execution = execute(
                self.deps.clone(),
                tool.handler.clone(),
                tool.spec.clone(),
                args,
                ctx,
                parsing,
            );
            tasks.spawn(async move {
                let (verdict, execution) = execution.await;
                (index, verdict, execution)
            });
        }
        let mut stopped = None;
        while let Some(result) = tasks.join_next().await {
            match result {
                Ok(result) => outcomes.push(result),
                Err(error) => {
                    batch_cancel.cancel();
                    stopped = Some(KernelError::TaskFailed(format!("tool batch: {error}")));
                }
            }
        }
        if let Some(error) = stopped {
            return Err(crate::round::RoundError::Stopped(error.into()));
        }
        outcomes.sort_unstable_by_key(|(index, _, _)| *index);
        for (index, verdict, outcome) in outcomes {
            self.settle(calls[index].id, outcome).await?;
            if let Some((code, verdict)) = verdict {
                self.deps
                    .registry
                    .report(&code, verdict, Some(self.session.id))
                    .await?;
            }
        }
        Ok(())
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
                EntryBody::ToolCallSettled { call: settled, outcome: Settlement::Ok, .. }
                    if settled == call
            )
        })
    }
}

/// What a scheduling call's arguments are parsed against beside its context: the time its batch
/// started and the time zone its Round sampled.
#[derive(Clone, Copy)]
struct ParseContext {
    now: DateTime<Utc>,
    timezone: Tz,
}

/// Run one ready call. One that the actor answers as it settles only has its arguments parsed.
///
/// Only plugin code is on trial, so only a plugin's outcome is also a verdict on its code.
async fn execute(
    deps: Arc<SessionDeps>,
    handler: Handler,
    spec: ToolSpec,
    args: serde_json::Map<String, serde_json::Value>,
    ctx: CallContext,
    parsing: ParseContext,
) -> (Option<(CodeRef, Verdict)>, Execution) {
    let parsed = match handler {
        Handler::Kernel(KernelTool::SessionSend) => {
            DelegationRequest::parse(args, &ctx.session.name, &ctx.working_dir, &deps.home)
                .map(Execution::Delegation)
        }
        Handler::Kernel(KernelTool::Child(call)) => {
            children::answer(&deps, call, ctx.session, args)
                .await
                .map(Execution::Result)
        }
        Handler::Kernel(KernelTool::Schedule(call)) => {
            ScheduleRequest::parse(call, args, ctx.session.id, parsing.now, parsing.timezone)
                .map(Execution::Schedule)
        }
        Handler::Kernel(KernelTool::Roam) => roam::decide(&deps, &ctx.session, args)
            .await
            .map(Execution::Roam),
        Handler::Kernel(KernelTool::ReplySkip) => Ok(Execution::Result(Outcome::Ok {
            value: REPLY_SKIPPED.into(),
            images: Vec::new(),
            outgoing: None,
        })),
        Handler::Host(tool) => Ok(Execution::Result(tool.call(ctx, args).await)),
        Handler::Plugin { code, tools, .. } => {
            let outcome = tools.call(ctx, &spec, args).await;
            let verdict = match &outcome {
                Outcome::Ok { .. } => Verdict::Ok,
                Outcome::Failed { failure } | Outcome::Unknown { failure } => {
                    Verdict::Failed(failure.clone())
                }
            };
            return (Some((code, verdict)), Execution::Result(outcome));
        }
    };
    (
        None,
        parsed.unwrap_or_else(|failure| Execution::Result(Outcome::Failed { failure })),
    )
}

/// One batch of a reply's calls, with what the whole reply shares.
#[derive(Clone, Copy)]
struct Batch<'a> {
    round: RoundId,
    snapshot: &'a Snapshot,
    plan: &'a ContextPlan,
    calls: &'a [&'a ToolCall],
    reply: Reply,
    timezone: Tz,
}

/// What decides whether a call that ends the turn may run: facts of the whole reply, known before
/// any call runs, so a refused one never reaches its tool.
#[derive(Clone, Copy)]
struct Reply {
    /// How many calls the reply proposes.
    calls: usize,
    /// Whether an interactive input awaits an answer.
    awaited: bool,
}

fn disclosed<'a>(
    snapshot: &'a Snapshot,
    plan: &ContextPlan,
    call: &ToolCall,
) -> Option<&'a SnapshotTool> {
    let (id, _) = plan.tools.iter().find(|(_, spec)| spec.name == call.name)?;
    snapshot.tools.iter().find(|tool| tool.id == *id)
}

fn prepare<'a>(
    snapshot: &'a Snapshot,
    plan: &ContextPlan,
    call: &ToolCall,
    reply: Reply,
    token: &CancellationToken,
    exports: &Exports,
) -> Result<(&'a SnapshotTool, serde_json::Map<String, serde_json::Value>), Failure> {
    let failure = |code: &str, message: String| Failure {
        code: code.into(),
        message,
        retryable: false,
    };
    if token.is_cancelled() {
        return Err(failure(
            code::CANCELLED,
            "not executed: the run was cancelled before this call".into(),
        ));
    }
    let tool = disclosed(snapshot, plan, call).ok_or_else(|| {
        failure(
            code::TOOL_UNAVAILABLE,
            format!("tool `{}` is not available in this Round", call.name),
        )
    })?;
    if let Handler::Plugin { name, code, .. } = &tool.handler
        && let Some(failed) = exports.failed(code)
    {
        return Err(failure(
            code::PLUGIN_ROLLED_BACK,
            rolled_back(name, &failed),
        ));
    }
    let args = arguments(&tool.spec, call)?;
    if let Handler::Kernel(tool) = tool.handler {
        reply.allows(tool)?;
    }
    Ok((tool, args))
}

/// The arguments of `call` as the tool of `spec` takes them.
pub(crate) fn arguments(
    spec: &ToolSpec,
    call: &ToolCall,
) -> Result<serde_json::Map<String, serde_json::Value>, Failure> {
    let invalid = |message| Failure {
        code: code::TOOL_INVALID_ARGUMENTS.into(),
        message,
        retryable: false,
    };
    match Arguments::parse(&call.arguments) {
        Arguments::Object(args) => spec
            .input_schema
            .accept(args)
            .map_err(|error| invalid(format!("invalid arguments for `{}`: {error}", call.name))),
        Arguments::Invalid { raw } => Err(invalid(format!(
            "arguments must be a JSON object; received: {}",
            raw.chars().take(200).collect::<String>()
        ))),
    }
}

impl Reply {
    /// Whether `tool` may run in this reply: one that ends the turn only as the sole call, and
    /// `reply_skip` only while no interactive input awaits an answer.
    fn allows(self, tool: KernelTool) -> Result<(), Failure> {
        let message = if tool.ends_turn() && self.calls > 1 {
            format!(
                "not executed: {} must be the only call in its turn; call it alone after your other work",
                tool.name()
            )
        } else if tool == KernelTool::ReplySkip && self.awaited {
            "not executed: someone is waiting for your reply; reply instead".into()
        } else {
            return Ok(());
        };
        Err(Failure {
            code: code::TOOL_REFUSED.into(),
            message,
            retryable: false,
        })
    }
}

/// A call bound to code that has failed: what happened, and what calls from the next Round
/// reach, since this Round's catalog stays bound to the failed code.
fn rolled_back(plugin: &PluginName, failed: &Failed<'_>) -> String {
    let cause = format!(
        "not executed: {plugin} failed with {} ({}: {})",
        described(CodeRef::from(failed.from).code, failed.factory),
        failed.failure.code,
        failed.failure.message
    );
    match failed.current {
        Some(code) => {
            let code = described(code, failed.factory);
            format!(
                "{cause} and was rolled back to {code}; calls from the next Round go to {code}."
            )
        }
        None => format!(
            "{cause}; nothing earlier can run, so its tools are unavailable from the next Round."
        ),
    }
}
