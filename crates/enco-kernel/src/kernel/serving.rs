//! What this node does for the others: it introduces itself to the Sessions there, runs the calls
//! they send it, and cancels the Run of a Session it holds.
use super::*;
use crate::{outcome, snapshot::SnapshotTool};

impl Kernel {
    /// What a Session on another node is told of this one before its calls run here: the node as it
    /// is now and as it is registered, which a draft in the home is not.
    pub fn introduction(&self) -> Introduction {
        Introduction {
            description: self.deps.node_description(&self.deps.registry.view()),
            home: self.deps.home.clone(),
            working_dir: self.deps.store.default_working_dir(),
        }
    }

    /// Cancel the Run that `session` is executing here now, for the owner at another node.
    ///
    /// None when this node does not hold the Session any more; it asks no other.
    pub async fn serve_cancel(
        &self,
        session: SessionId,
    ) -> Result<Option<CancelAnswer>, KernelError> {
        if self.deps.store.elsewhere(session).await?.is_some() {
            return Ok(None);
        }
        match self.cancel_here(session) {
            Err(KernelError::SessionStopped(_, reason)) => Ok(Some(Err(reason))),
            signalled => signalled.map(|signalled| Some(Ok(signalled))),
        }
    }

    /// Run `call`, which a Session on another node proposed, as if that Session were here.
    ///
    /// It works in this node's default working directory, with its home and the variables it has
    /// registered now. Once `cancel` is cancelled no tool begins, and one that has begun
    /// ends soon. Returns once the tool has ended; what its outcome names is in this node's store
    /// then.
    pub async fn serve_call(
        &self,
        call: RemoteCall,
        cancel: CancellationToken,
    ) -> Result<Result<StoredOutcome, Refusal>, KernelError> {
        let store = &self.deps.store;
        let root = store.committed_session(call.root).await?;
        // While this node has not heard of a later hold either, it runs the call all the same, and
        // the root is told of it with the rest of what was done in the one that ended.
        if root.is_some_and(|root| root.binding.epoch > call.hold) {
            return Ok(Err(Refusal::HoldEnded));
        }
        let tool = self.deps.snapshot.tool(&call.tool);
        let Some(SnapshotTool {
            spec,
            spec_with_node: Some(_),
            handler: Handler::Host(tool),
        }) = tool
        else {
            return Ok(Err(Refusal::UnknownTool));
        };
        let arguments = match spec.input_schema.accept(call.arguments) {
            Ok(arguments) => arguments,
            Err(error) => {
                let reason = error.to_string();
                return Ok(Err(Refusal::InvalidArguments { reason }));
            }
        };
        // No one waits for the call any more, or this node shuts down: it did not begin, and whoever
        // still waits is told so.
        if cancel.is_cancelled() {
            return Ok(Err(Refusal::NotServing));
        }
        let ctx = CallContext {
            session: call.session,
            node: Some(store.node().name),
            working_dir: store.default_working_dir(),
            environment: self.deps.registry.view().environment.clone(),
            call: call.call,
            cancel,
            result_budget: limits::TOOL_RESULT_INLINE_BYTES,
        };
        let outcome = tool.call(ctx, arguments).await;
        Ok(Ok(outcome::store(&self.deps, outcome).await?))
    }
}
