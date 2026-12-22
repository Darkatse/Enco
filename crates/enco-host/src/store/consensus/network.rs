//! The replica's transport: what it sends goes to another member over the link, and what
//! another member sends of the control plane is answered here.
use super::{
    Machine, ReplicaId, TypeConfig, Vote,
    group::Alignment,
    submit::{self, Admission},
    wire::{self, Append, Appended, Submitted},
};
use crate::{
    sqlite::Ordered,
    store::{Database, content::Contents, control, exchange::Exchange},
};
use enco_core::NodeId;
use enco_kernel::{ControlError, SubmitError, Unavailable};
use enco_space::Command;
use openraft::{
    EmptyNode, Raft, RaftNetworkFactory, RaftNetworkV2,
    errors::{RPCError, ReplicationClosed, StreamingError, Unreachable},
    network::RPCOption,
    raft::{AppendEntriesRequest, AppendResult, SnapshotResponse, VoteRequest, VoteResponse},
    type_config::alias::SnapshotOf,
};
use std::{sync::Arc, time::Duration};

/// How long a request to another member may take before the replica gives it up.
///
/// It is long enough for a request as large as a message may be to cross a slow connection:
/// nothing waits for a member that only learns the log, and a lost connection fails its requests
/// by itself. The time openraft offers with a request follows from its heartbeat interval, which
/// says nothing about how long entries take to cross.
const REQUEST_DEADLINE: Duration = Duration::from_secs(60);

/// The other members' replicas, each reached through the store's exchange.
pub(super) struct Members {
    exchange: Arc<Exchange>,
}

impl Members {
    pub(super) fn over(exchange: Arc<Exchange>) -> Self {
        Self { exchange }
    }
}

/// One other member's replica.
pub(super) struct ToMember {
    exchange: Arc<Exchange>,
    member: NodeId,
}

impl RaftNetworkFactory<TypeConfig> for Members {
    type Network = ToMember;

    async fn new_client(&mut self, replica: ReplicaId, _: &EmptyNode) -> ToMember {
        ToMember {
            exchange: Arc::clone(&self.exchange),
            member: replica.node,
        }
    }
}

fn unreached(reason: impl ToString) -> Unreachable<TypeConfig> {
    Unreachable::from_string(reason)
}

impl RaftNetworkV2<TypeConfig> for ToMember {
    type SnapshotData = Vec<control::TableWrite>;

    async fn append_entries(
        &mut self,
        request: AppendEntriesRequest<TypeConfig>,
        _: RPCOption,
    ) -> Result<AppendResult<TypeConfig>, RPCError<TypeConfig>> {
        let body = Append::fitting(request).map_err(unreached)?;
        let answer = self.exchange.append(self.member, &body);
        let answer = tokio::time::timeout(REQUEST_DEADLINE, answer)
            .await
            .map_err(|_| unreached(format!("member {} did not answer in time", self.member)))?
            .map_err(unreached)?;
        let appended: Appended = wire::decode(&answer).map_err(unreached)?;
        Ok(appended.into())
    }

    /// One member votes, so no replica asks another for a vote; the request has no form on the
    /// link.
    async fn vote(
        &mut self,
        _: VoteRequest<TypeConfig>,
        _: RPCOption,
    ) -> Result<VoteResponse<TypeConfig>, RPCError<TypeConfig>> {
        Err(unreached("no other member votes").into())
    }

    /// The log is never purged, so every member is sent entries; a snapshot has no form on the
    /// link.
    async fn full_snapshot(
        &mut self,
        _: Vote,
        _: SnapshotOf<TypeConfig, Vec<control::TableWrite>>,
        _: impl Future<Output = ReplicationClosed> + openraft::OptionalSend + 'static,
        _: RPCOption,
    ) -> Result<SnapshotResponse<TypeConfig>, StreamingError<TypeConfig>> {
        Err(unreached("a snapshot is not sent to another member").into())
    }
}

/// What answers the control plane's requests of the other members: this node's replica, and
/// the gate a handed command passes before it is written.
pub(super) struct Answerer {
    raft: Raft<TypeConfig, Machine>,
    alignment: Arc<Alignment>,
    database: Ordered<Database>,
    contents: Arc<Contents>,
}

impl Answerer {
    pub(super) fn new(
        raft: Raft<TypeConfig, Machine>,
        alignment: Arc<Alignment>,
        database: Ordered<Database>,
        contents: Arc<Contents>,
    ) -> Self {
        Self {
            raft,
            alignment,
            database,
            contents,
        }
    }

    /// Answer an incoming `Append` body from the leader; none when it goes unanswered.
    ///
    /// A request that does not decode or that a stopped replica cannot take is let go unanswered:
    /// its sender finds no answer and sends again.
    pub(super) async fn append(&self, body: &[u8]) -> Option<Vec<u8>> {
        let append: Append = match wire::decode(body) {
            Ok(append) => append,
            Err(error) => {
                tracing::error!(
                    %error,
                    "an Append from another member is not one this replica reads"
                );
                return None;
            }
        };
        match self.raft.append_entries(append.into()).await {
            Ok(result) => encoded(&Appended::from(result)),
            // A replica that cannot take the entries, above all one that has stopped, lets the
            // request go unanswered: its sender finds no answer and sends again.
            Err(error) => {
                tracing::debug!(%error, "an Append of another member was not answered");
                None
            }
        }
    }

    /// Answer an incoming `Submit` body handed to this node; none when it does not decode.
    ///
    /// Answers even after this node's replica has stopped (`Submitted::Stopped`) rather than
    /// leaving the sender waiting.
    pub(super) async fn submit(&self, body: &[u8]) -> Option<Vec<u8>> {
        let command: Command = match wire::decode(body) {
            Ok(command) => command,
            Err(error) => {
                tracing::error!(
                    %error,
                    "a Submit from another member is not one this replica reads"
                );
                return None;
            }
        };
        encoded(&self.submitted(command).await)
    }

    /// How the command handed to this node came out.
    ///
    /// The one gate and the one write decide the answer, whether this node leads or not: a
    /// node that does not lead is refused before anything is written, and answers `Failed`
    /// rather than hand the command on. It always answers: a fault met with silence would cost
    /// the sender the whole deadline, and nothing was written for one. The answer carries what
    /// happened, not this node's words for it: the sender says it of the leader.
    async fn submitted(&self, command: Command) -> Submitted {
        let failed = |error: &dyn std::fmt::Display| Submitted::Failed {
            reason: error.to_string(),
        };
        match submit::admit(&self.database, &self.contents, &command).await {
            Ok(Admission::Decided) => Submitted::Decided,
            Ok(Admission::Lacking(lacking)) => Submitted::Lacking {
                content: lacking.into_content(),
            },
            Ok(Admission::Open) => {
                match submit::write(&self.raft, &self.alignment, command).await {
                    Ok(()) => Submitted::Decided,
                    Err(SubmitError::Control(ControlError::Unavailable(
                        Unavailable::Stopped { reason },
                    ))) => Submitted::Stopped { reason },
                    Err(SubmitError::Control(ControlError::DecisionUnknown { reason, .. })) => {
                        Submitted::DecisionUnknown { reason }
                    }
                    Err(error) => failed(&error),
                }
            }
            Err(error) => failed(&error),
        }
    }
}

/// `answer` as the bytes the link carries; none when it does not encode.
fn encoded(answer: &impl serde::Serialize) -> Option<Vec<u8>> {
    wire::encode(answer)
        .inspect_err(
            |error| tracing::error!(%error, "the answer to another member was not encoded"),
        )
        .ok()
}
