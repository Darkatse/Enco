use crate::StoreError;
use async_trait::async_trait;
use enco_core::*;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// The Space's other nodes, as the Sessions here work on them from afar.
#[async_trait]
pub trait RemoteNodes: Send + Sync {
    /// Ask `node` to introduce itself, which changes nothing there.
    async fn introduction(&self, node: NodeId) -> Result<Introduction, IntroductionError>;

    /// Have `node` run `call` as if the Agent were there, and wait for what it came to.
    ///
    /// What the outcome names is in this node's store when this returns; it fails when the store
    /// cannot take it. Dropping the future gives the call up, and `node` stops it
    /// once it hears of that.
    async fn call(
        &self,
        node: NodeId,
        call: &RemoteCall,
    ) -> Result<Result<StoredOutcome, RemoteCallError>, StoreError>;

    /// Have `node`, which holds `session`, cancel the Run going there, as
    /// [`Kernel::serve_cancel`](crate::Kernel::serve_cancel) does.
    ///
    /// None when no answer came soon: whether the Run goes on is not known then.
    async fn cancel(&self, node: NodeId, session: SessionId) -> Option<CancelAnswer>;
}

/// What a node answers that is asked to cancel the Run of a Session it holds: whether there was
/// one, or the failure that stopped the Session.
pub type CancelAnswer = Result<bool, String>;

/// A call that one node sends another to run, with everything the other needs for it.
///
/// The other looks up nothing in its own copy of the tree, which may have stopped.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RemoteCall {
    /// The tree of the Session, by its root.
    pub root: SessionId,
    /// The hold of the tree in which the Session proposed the call.
    pub hold: Epoch,
    /// The Session that proposed it.
    pub session: SessionRef,
    /// The call's own identity.
    pub call: CallId,
    /// The tool, by name.
    pub tool: String,
    /// What the tool is given.
    pub arguments: Map<String, Value>,
}

/// Why a node did not introduce itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntroductionError {
    /// This node is not connected with it, so it was not asked.
    NotConnected,
    /// It was asked, and no answer came that this node reads.
    NoAnswer,
}

/// Why no outcome of a call came from the node that was to run it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoteCallError {
    /// This node is not connected with it, so the call was not sent.
    NotConnected,
    /// It ran nothing, for this reason.
    Refused(Refusal),
    /// It may have run the call: the call was sent, and the outcome did not arrive whole.
    NoAnswer,
}

/// Why a node did not run a call that another sent it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Refusal {
    /// Enco there is starting or shutting down.
    ///
    /// It says this as well of a call that was given up before it began, which no one waits for.
    NotServing,
    /// A later hold of the tree has begun: another node carries on what the Session was doing.
    HoldEnded,
    /// It has no such tool that uses its machine.
    UnknownTool,
    /// The arguments do not fit the tool as that node has it.
    InvalidArguments {
        /// Which argument, and why.
        reason: String,
    },
}
