//! Calls that run on this node: a tool runs them, or the kernel answers them itself.
use super::*;
use crate::{builtin::REPLY_SKIPPED, nodes::OtherNodes};

/// What the arguments of a kernel tool are read against beside the call's context.
#[derive(Clone)]
pub(super) struct ParseContext {
    /// The time the call's batch started.
    pub now: DateTime<Utc>,
    /// The time zone its Round sampled.
    pub timezone: Tz,
    /// The other nodes its Round knows, which the model names: a node that has taken one's name
    /// since is not the one it means.
    pub other_nodes: OtherNodes,
}

/// Run a call of `tool` on this node. One that the actor answers as it settles only has its
/// arguments parsed.
pub(super) async fn run(
    deps: Arc<SessionDeps>,
    tool: SnapshotTool,
    arguments: Map<String, Value>,
    ctx: CallContext,
    parsing: ParseContext,
) -> Ran {
    let parsed = match tool.handler {
        Handler::Kernel(KernelTool::SessionSend) => {
            DelegationRequest::parse(&deps, &ctx, arguments).map(Returned::Delegation)
        }
        Handler::Kernel(KernelTool::Child(call)) => {
            children::answer(&deps, call, ctx.session, arguments)
                .await
                .map(Returned::Outcome)
        }
        Handler::Kernel(KernelTool::Schedule(call)) => {
            let ParseContext { now, timezone, .. } = parsing;
            ScheduleRequest::parse(call, arguments, ctx.session.id, now, timezone)
                .map(Returned::Schedule)
        }
        Handler::Kernel(KernelTool::Roam) => {
            roam::decide(&deps, &parsing.other_nodes, &ctx.session, arguments)
                .await
                .map(Returned::Roam)
        }
        Handler::Kernel(KernelTool::ReplySkip) => Ok(Returned::Outcome(Outcome::Ok {
            value: REPLY_SKIPPED.into(),
            images: Vec::new(),
            outgoing: None,
        })),
        Handler::Host(host) => Ok(Returned::Outcome(host.call(ctx, arguments).await)),
        Handler::Plugin { code, tools, .. } => {
            let outcome = tools.call(ctx, &tool.spec, arguments).await;
            let verdict = match &outcome {
                Outcome::Ok { .. } => Verdict::Ok,
                Outcome::Failed { failure } | Outcome::Unknown { failure } => {
                    Verdict::Failed(failure.clone())
                }
            };
            return Ran {
                returned: Returned::Outcome(outcome),
                verdict: Some((code, verdict)),
            };
        }
    };
    let refused = |failure| Returned::Outcome(Outcome::Failed { failure });
    parsed.unwrap_or_else(refused).into()
}
