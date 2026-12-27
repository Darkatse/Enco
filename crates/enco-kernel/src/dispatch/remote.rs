//! Calls that name another node: it runs them, and they settle here as any other.
use super::*;
use crate::outcome::NoResult;

/// Have `node` run `call`, whose tool has `effect`.
///
/// Once cancelled it waits no longer: `node` stops the call, and how far it came is not known here.
pub(super) async fn run(
    deps: Arc<SessionDeps>,
    node: NodeRef,
    call: RemoteCall,
    effect: Effect,
    cancel: CancellationToken,
) -> Result<Ran, StoreError> {
    let running = deps.remote_tools.call(node.id, &call);
    let returned = match cancel.run_until_cancelled(running).await {
        Some(answered) => match answered? {
            Ok(result) => Returned::Stored(result),
            Err(error) => {
                let here = deps.store.node().name;
                Returned::Outcome(without_result(error, &call.tool, effect, &here, &node.name))
            }
        },
        None => Returned::Outcome(NoResult::Cancelled(&node.name).outcome(effect)),
    };
    Ok(returned.into())
}

/// The outcome of a call of `tool`, which has `effect`, when `error` is why no result of it came to
/// `here` from the node `there`.
fn without_result(
    error: RemoteError,
    tool: &str,
    effect: Effect,
    here: &NodeName,
    there: &NodeName,
) -> Outcome {
    let not_executed = |code: &str, retryable, reason: String| Outcome::Failed {
        failure: Failure {
            code: code.into(),
            message: format!("not executed: {reason}"),
            retryable,
        },
    };
    match error {
        RemoteError::NoAnswer => NoResult::NoAnswer(there).outcome(effect),
        RemoteError::NotConnected => {
            let reason = format!("`{here}` is not connected with `{there}` now");
            not_executed(code::TOOL_REFUSED, true, reason)
        }
        RemoteError::Refused(Refusal::NotServing) => {
            let reason = format!("Enco on `{there}` is starting or shutting down");
            not_executed(code::TOOL_REFUSED, true, reason)
        }
        RemoteError::Refused(Refusal::HoldEnded) => {
            let reason = "another node carries on your work now".into();
            not_executed(code::TOOL_REFUSED, false, reason)
        }
        RemoteError::Refused(Refusal::UnknownTool) => {
            let reason = format!("`{there}` has no tool `{tool}`");
            not_executed(code::TOOL_UNAVAILABLE, false, reason)
        }
        RemoteError::Refused(Refusal::InvalidArguments { reason }) => {
            let reason = format!("`{there}` does not take these arguments: {reason}");
            not_executed(code::TOOL_INVALID_ARGUMENTS, false, reason)
        }
    }
}
