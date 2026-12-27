use crate::Environment;
use async_trait::async_trait;
use enco_core::*;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

/// A capability the host implements; plugins' tools reach dispatch through their exports.
#[async_trait]
pub trait Tool: Send + Sync {
    /// Model-facing contract, frozen into the Round's plan.
    fn spec(&self) -> ToolSpec;
    /// The host code implementing the invocation.
    fn code(&self) -> NativeCode;
    /// Whether what a call does or answers depends on the node it runs on: on its files, its
    /// programs or its home.
    ///
    /// A call of such a tool can name another node of the Space to run on. It runs there as any
    /// call does; only the further calls that its result suggests have to name that node, which
    /// [`CallContext::node`] gives.
    fn uses_machine(&self) -> bool;
    /// Execute a call whose disclosure and arguments dispatch has already checked.
    ///
    /// The arguments fit the tool's schema, with optional properties given as null removed.
    /// Respond to cancellation and wait until started work is quiescent before returning.
    /// Pageable results should fit `ctx.result_budget` and explain how to continue.
    async fn call(
        &self,
        ctx: CallContext,
        args: serde_json::Map<String, serde_json::Value>,
    ) -> Outcome;
    /// What `call` came to, when it was cut off before that was recorded; none when nothing says.
    ///
    /// A tool whose effects leave a record of the call answers from it as [`Tool::call`] would
    /// have, and changes nothing. `args` are what the call was given. The kernel asks for a call
    /// that started, or may have at a node the tree was taken over from, and is not read-only. It
    /// settles one without an answer as unknown.
    async fn interrupted_call(
        &self,
        _call: CallId,
        _args: serde_json::Map<String, serde_json::Value>,
    ) -> Option<Outcome> {
        None
    }
}

/// Invocation identity, what the call works with on the node it runs on, cooperative cancellation
/// and the inline result budget.
pub struct CallContext {
    /// Session which proposed the call, with the name it has as the call starts.
    pub session: SessionRef,
    /// This node, when it is another than the one the Session is on: a call that the result suggests
    /// names it, or it would run where the Session is.
    pub node: Option<NodeName>,
    /// Where a relative path starts: the working directory pinned for the Round, or this node's
    /// default one for a call that another node sent.
    pub working_dir: WorkingDir,
    /// The variables for a process the call starts, as registered when the Round started, or when
    /// a call that another node sent arrived.
    pub environment: Arc<Environment>,
    /// Host-assigned identity used for durable settlement.
    pub call: CallId,
    /// Cancelled once no one waits for the result.
    pub cancel: CancellationToken,
    /// Maximum inline result size in bytes, including any continuation instructions.
    pub result_budget: usize,
}
