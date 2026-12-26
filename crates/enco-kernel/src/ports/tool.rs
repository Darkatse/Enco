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

/// Invocation identity, what the Round pinned for its calls, cooperative cancellation and the
/// inline result budget.
pub struct CallContext {
    /// Session which proposed the call, with the name it has as the call starts.
    pub session: SessionRef,
    /// Working directory pinned for this Round.
    pub working_dir: WorkingDir,
    /// The variables registered when this Round started, for a process the call starts.
    pub environment: Arc<Environment>,
    /// Host-assigned identity used for durable settlement.
    pub call: CallId,
    /// Child of the Run cancellation token.
    pub cancel: CancellationToken,
    /// Maximum inline result size in bytes, including any continuation instructions.
    pub result_budget: usize,
}
