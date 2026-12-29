use crate::{Store, StoreError};
use async_trait::async_trait;
use enco_core::{
    BaseUrl, ChannelAccount, CodeRef, Failure, FileData, MappingOrigin, NodeName, Outgoing, RunEnd,
    SecretName,
};
use serde_json::Value;
use std::{collections::BTreeMap, sync::Arc, time::Duration};
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;
mod message;
pub use message::*;

/// Opens accounts through one loaded, pure protocol mapper.
#[async_trait]
pub trait Channel: Send + Sync {
    /// Ask the service which account `settings` reach, recording this mapper code for all calls.
    ///
    /// Any node may ask, whether it holds the account or not, and learns that it can serve it.
    async fn identify(
        &self,
        settings: &ChannelSettings,
        code: CodeRef,
        store: Arc<dyn Store>,
    ) -> Result<Arc<dyn IdentifiedChannel>, ChannelCallError>;
}

/// An account the service answered for, over which nothing is sent yet.
pub trait IdentifiedChannel: Send + Sync {
    /// The account.
    fn identity(&self) -> ChannelIdentity;
    /// The account's connection in `hold`, by which every request of it goes.
    fn connect(&self, hold: Arc<dyn ChannelHold>) -> Arc<dyn ChannelAdapter>;
}

/// This node's hold of a channel account, by which it speaks to the service for the account.
///
/// Only the node that has one does, and only while it is in contact with the rest of its Space.
#[async_trait]
pub trait ChannelHold: Send + Sync {
    /// Wait until this node may send the service a request.
    ///
    /// It may at once unless it has been out of contact for too long; then it waits until contact
    /// is back. Fails when the hold ends meanwhile, or the connection is to stop.
    async fn may_send(&self) -> Result<(), NotSent>;
    /// Resolve once this node may send nothing for now, so nothing should stay open to the service.
    async fn suspended(&self);
}

/// A request that was not sent, for this node may not speak for the account any more.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("nothing was sent: this node does not serve the channel account any more")]
pub struct NotSent;

/// The service and secret names chosen for one connection; values remain in transport.
#[derive(Clone)]
pub struct ChannelSettings {
    /// HTTP origin and optional base path used by this connection.
    pub base_url: BaseUrl,
    /// The mapper's declared credential names mapped to the secrets that fill them; these are
    /// the secrets the connection reads.
    pub secrets: BTreeMap<String, SecretName>,
}

/// Stable account identity declared by a mapper.
#[derive(Clone)]
pub struct ChannelIdentity {
    /// A nonempty protocol name without colons, such as `telegram`.
    pub protocol: String,
    /// A nonempty, opaque account ID within that protocol; colons are allowed.
    pub account: String,
    /// Protocol facts needed by subsequent mapper calls.
    pub facts: Value,
}

impl ChannelIdentity {
    /// The account, as its state and its hold go by it.
    pub fn channel_account(&self) -> ChannelAccount {
        ChannelAccount::new(&self.protocol, &self.account)
    }
}

/// One arrival's messages and protocol checkpoint, delivered in receive order.
pub enum ChannelReading {
    /// Accept the messages in order before committing the optional protocol checkpoint.
    Batch {
        /// Messages emitted by this arrival, each accepted at most once by its key.
        messages: Vec<ChannelMessage>,
        /// The next committed protocol state; absent leaves it unchanged.
        protocol: Option<Value>,
        /// Complete after acceptance when request-based reading must wait before reading again.
        accepted: Option<oneshot::Sender<()>>,
        /// Completes after all receipt acknowledgments finish; answers must wait for it.
        acknowledged: oneshot::Receiver<()>,
    },
    /// Clear a protocol checkpoint rejected by the mapper before reading from its initial state.
    Reset {
        /// Why the checkpoint was rejected.
        failure: Failure,
        /// Complete after the cleared checkpoint is committed.
        accepted: oneshot::Sender<()>,
    },
}

/// A protocol failure and the facts that determine retry and settlement.
#[derive(Debug, thiserror::Error)]
#[error("{}: {}", .failure.code, .failure.message)]
pub struct ChannelFault {
    /// The reported failure.
    pub failure: Failure,
    /// Effects may have occurred, forbidding automatic resend.
    pub unknown: bool,
    /// The connection is unusable, rather than only this destination.
    pub fatal: bool,
    /// Protocol-requested delay before another attempt.
    pub retry_after: Option<Duration>,
    /// Recorded response call when this failure arose while mapping a response.
    pub origin: Option<MappingOrigin>,
}

/// A mapper or protocol failure, distinct from failing to record its evidence.
#[derive(Debug, thiserror::Error)]
pub enum ChannelCallError {
    /// The mapper or remote protocol rejected the operation.
    #[error(transparent)]
    Protocol(Box<ChannelFault>),
    /// Persistence failed; the operation must stop rather than treating this as a protocol refusal.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// Nothing of the operation reached the service, or no more of it did: the hold ended.
    #[error(transparent)]
    NotSent(#[from] NotSent),
}

impl From<ChannelFault> for ChannelCallError {
    fn from(fault: ChannelFault) -> Self {
        Self::Protocol(Box::new(fault))
    }
}

/// The confirmed result of sending one part.
pub struct ChannelSent {
    /// Protocol ID, absent when the protocol does not expose one.
    pub message: Option<String>,
    /// The recorded call interpreting the send response.
    pub origin: MappingOrigin,
}

/// A command offered by the host in protocol menus.
pub struct ChannelCommand {
    /// Which host command this is.
    pub kind: ChannelCommandKind,
    /// Menu explanation supplied by the host.
    pub description: String,
    /// Applies in private conversations: one-to-one ones, and those in a realm the owner declared
    /// private.
    pub direct: bool,
    /// Applies in group conversations that are not private.
    pub group: bool,
}

/// The commands understood by the connection owner.
pub enum ChannelCommandKind {
    /// List or select Sessions.
    Session,
    /// Stop current work.
    Cancel,
    /// Return to a previous message.
    Backtrack,
    /// Show the conversation's Session and its context.
    Status,
    /// Compact the conversation's history when its Session's next Run starts.
    Compact,
    /// Start the conversation over; its earlier messages stay recorded.
    Clear,
    /// Change who can address the Agent in a group.
    Everyone,
    /// Halt a Session subtree.
    Halt,
    /// Archive a named Session subtree.
    Archive,
    /// Take a named root's tree over from a node that is out of reach.
    Takeover,
}

/// A Run's current progress, containing only public tool names and outcomes.
#[derive(Clone)]
pub struct ChannelActivity {
    /// Whole seconds elapsed since the Run started.
    pub elapsed_seconds: u32,
    /// The latest tools in their start order, oldest first.
    pub tools: Vec<ChannelToolActivity>,
}

/// One tool call visible in a Run's progress view.
#[derive(Clone)]
pub struct ChannelToolActivity {
    /// The tool's model-visible name, without its arguments.
    pub name: String,
    /// The other node that runs the call; none when it runs where the Session is.
    pub node: Option<NodeName>,
    /// The call's current outcome.
    pub state: ChannelToolState,
    /// The value of the first argument that the call's schema requires, which says what the call
    /// is about; empty when it requires none.
    ///
    /// It is on one line, and one that the host shortened ends in `…`.
    pub argument: String,
}

/// A tool's current state in a progress view.
#[derive(Clone, Copy)]
pub enum ChannelToolState {
    /// The call is still running.
    Running,
    /// The call succeeded.
    Ok,
    /// The call failed.
    Failed,
    /// The call may have taken effect but its outcome is unknown.
    Unknown,
}

/// How a Run turned out, left in place of its view where the view was only for display.
#[derive(Clone)]
pub struct ChannelActivityEpilogue {
    /// Whole seconds the Run took.
    pub elapsed_seconds: u32,
    /// Number of Rounds the Run used.
    pub rounds: u32,
    /// How the Run ended.
    pub end: RunEnd,
    /// Whether it finished without sending its last reply.
    pub unsent: bool,
    /// Shortened first line of its last reply, sent or not; empty when it has none.
    pub excerpt: String,
}

/// How a Run's view in a conversation should be updated.
#[derive(Clone)]
pub enum ChannelActivityUpdate {
    /// Show or refresh the live progress view.
    View(ChannelActivity),
    /// End the view with the Run's epilogue: rewrite the view, or create one when none is shown.
    Epilogue(ChannelActivityEpilogue),
    /// Remove the view.
    Remove,
}

/// The time the host leaves before each protocol message sent through one connection.
#[derive(Clone, Copy)]
pub struct ChannelPacingGap {
    /// Minimum milliseconds between the previous send finishing and the next send starting.
    pub minimum_ms: u32,
    /// Maximum extra milliseconds, chosen randomly before every send, including the first.
    pub jitter_ms: u32,
}

/// Doubling waits between attempts of one channel operation, from one second up to
/// [`CHANNEL_MAX_BACKOFF`](crate::CHANNEL_MAX_BACKOFF).
pub struct ChannelBackoff(Duration);

impl Default for ChannelBackoff {
    fn default() -> Self {
        Self(Duration::from_secs(1))
    }
}

impl ChannelBackoff {
    /// The wait before the next attempt: the one the protocol asked for, or else the current
    /// backoff. Either way the backoff then doubles.
    pub fn next(&mut self, asked: Option<Duration>) -> Duration {
        let wait = asked.unwrap_or(self.0);
        self.0 = (self.0 * 2).min(crate::CHANNEL_MAX_BACKOFF);
        wait
    }
}

/// The connection of one account in one hold, using the same mapper code until it is stopped.
#[async_trait]
pub trait ChannelAdapter: Send + Sync {
    /// The mapper's declared gap before each send; absent sends each as soon as it is ready.
    fn pacing(&self) -> Option<ChannelPacingGap>;
    /// Receive arrivals without waiting for preparation; drain receipt acknowledgments on stop.
    async fn receive(
        &self,
        protocol: Option<Value>,
        readings: mpsc::UnboundedSender<ChannelReading>,
        stop: CancellationToken,
    ) -> Result<(), ChannelCallError>;
    /// Fetch the file at an attachment's locator; an address from content outside the mapper's
    /// origins is unavailable. Reads have no external effects.
    async fn fetch_file(&self, locator: &str) -> Result<Fetched<Vec<u8>>, ChannelCallError>;
    /// Fetch the messages at a quote's locator, in protocol order. Reads have no external effects.
    async fn fetch_quote(
        &self,
        locator: &str,
    ) -> Result<Fetched<Vec<ChannelQuotedMessage>>, ChannelCallError>;
    /// Fetch the conversation name at a locator. Reads have no external effects.
    async fn fetch_conversation_name(
        &self,
        locator: &str,
    ) -> Result<Fetched<String>, ChannelCallError>;
    /// Lay out all content as ordered protocol messages; at least one, none empty.
    async fn split(
        &self,
        message: Outgoing<FileData>,
    ) -> Result<Vec<Outgoing<FileData>>, ChannelCallError>;
    /// Send once without internal retries, retaining evidence for the returned outcome.
    async fn send(
        &self,
        target: &str,
        message: &Outgoing<FileData>,
    ) -> Result<ChannelSent, ChannelCallError>;
    /// Offer the host's commands in the protocol's menus.
    async fn commands(&self, commands: &[ChannelCommand]) -> Result<(), ChannelCallError>;
    /// Answer an accepted message after its receipt acknowledgment completes.
    async fn respond(&self, handle: &str, text: Option<&str>) -> Result<(), ChannelCallError>;
    /// Create, refresh, rewrite or remove a Run's view; returns the protocol's ID for it, if the
    /// protocol gives one.
    async fn activity(
        &self,
        target: &str,
        shown: Option<&str>,
        update: &ChannelActivityUpdate,
    ) -> Result<Option<String>, ChannelCallError>;
    /// Show in `target` that the Agent is working, when the protocol can; nothing is kept.
    async fn presence(&self, target: &str) -> Result<(), ChannelCallError>;
    /// Open a child Session's own conversation beside `beside`, returning its ID.
    ///
    /// `None` when the mapper knows the protocol cannot open one there; a protocol's refusal is an
    /// error.
    async fn open_conversation(
        &self,
        beside: &str,
        session: &[String],
    ) -> Result<Option<String>, ChannelCallError>;
    /// Put away a conversation opened for a child Session once that Session is archived.
    async fn close_conversation(&self, target: &str) -> Result<(), ChannelCallError>;
}
