//! Whether a call may start, and what it starts with.
use super::*;
use crate::arguments::CallArguments;

/// What decides whether a call that ends the turn may run: facts of the whole reply, known before
/// any call runs, so a refused one never reaches its tool.
#[derive(Clone, Copy)]
pub(super) struct Reply {
    /// How many calls the reply proposes.
    pub calls: usize,
    /// Whether an interactive input awaits an answer.
    pub awaited: bool,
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

/// The tool that `call` names, once `plan` has disclosed it.
pub(super) fn disclosed<'a>(
    snapshot: &'a Snapshot,
    plan: &ContextPlan,
    call: &ToolCall,
) -> Option<&'a SnapshotTool> {
    let disclosed = plan.disclosed(&call.name)?;
    snapshot.tool(&disclosed.name)
}

/// A call that may start.
pub(super) struct Prepared<'a> {
    pub tool: &'a SnapshotTool,
    /// What the tool is given.
    pub arguments: Map<String, Value>,
    pub executor: Executor,
}

/// Check `call`, one of `batch`, and find who runs it; fails with why it does not start.
///
/// `exports` are the plugins as they stand now: code that failed since the Round began runs no more.
pub(super) fn prepare<'a>(
    batch: &Batch<'a>,
    call: &ToolCall,
    token: &CancellationToken,
    exports: &Exports,
) -> Result<Prepared<'a>, Failure> {
    let Batch {
        snapshot,
        plan,
        reply,
        ..
    } = *batch;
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
    let CallArguments { node, for_tool } = snapshot.arguments(tool, call)?;
    let other_node = match node {
        Some(name) => snapshot.other_node(&name)?,
        None => None,
    };
    let executor = match other_node {
        Some(node) => Executor::Remote { node: node.clone() },
        None => Executor::Local { code: tool.code() },
    };
    if let Handler::Kernel(tool) = tool.handler {
        reply.allows(tool)?;
    }
    Ok(Prepared {
        tool,
        arguments: for_tool,
        executor,
    })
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
