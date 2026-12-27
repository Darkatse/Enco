//! What each call of a reply starts with, and whether it still may once its turn has come.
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

/// A call that the reply proposes.
pub(super) struct Proposed<'a> {
    pub id: CallId,
    /// What it starts with once its turn comes, or why it does not run.
    pub prepared: Result<Prepared<'a>, Failure>,
}

/// What a call starts with.
pub(super) struct Prepared<'a> {
    pub tool: &'a SnapshotTool,
    /// What the tool is given.
    pub arguments: Map<String, Value>,
    pub executor: Executor,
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

/// Check `call` and find who runs it, from what the Round and the reply alone tell; fails with why
/// it does not run.
pub(super) fn prepare<'a>(
    snapshot: &'a Snapshot,
    plan: &ContextPlan,
    reply: Reply,
    call: &ToolCall,
) -> Result<Prepared<'a>, Failure> {
    let tool = disclosed(snapshot, plan, call).ok_or_else(|| Failure {
        code: code::TOOL_UNAVAILABLE.into(),
        message: format!("tool `{}` is not available in this Round", call.name),
        retryable: false,
    })?;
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

impl Proposed<'_> {
    /// Whether it changes nothing: its tool only reads, or it does not run.
    pub fn read_only(&self) -> bool {
        let prepared = self.prepared.as_ref();
        prepared.map_or(true, |call| call.tool.spec.effect == Effect::ReadOnly)
    }

    /// The other node it is to run on; none when it runs here, or not at all.
    pub fn other_node(&self) -> Option<&NodeRef> {
        match &self.prepared.as_ref().ok()?.executor {
            Executor::Remote { node } => Some(node),
            Executor::Local { .. } => None,
        }
    }

    /// What it starts with, now that its turn has come; fails with why it does not run.
    ///
    /// Two things may have changed since it was prepared: `token` may be cancelled, and the plugin
    /// code it is bound to may have failed, which `exports`, the plugins as they stand now, tell.
    pub fn admit(
        &self,
        token: &CancellationToken,
        exports: &Exports,
    ) -> Result<&Prepared<'_>, Failure> {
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
        let prepared = self.prepared.as_ref().map_err(Clone::clone)?;
        if let Handler::Plugin { name, code, .. } = &prepared.tool.handler
            && let Some(failed) = exports.failed(code)
        {
            return Err(failure(
                code::PLUGIN_ROLLED_BACK,
                rolled_back(name, &failed),
            ));
        }
        Ok(prepared)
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
