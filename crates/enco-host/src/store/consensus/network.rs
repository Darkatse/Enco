//! The voter's transport: what it sends goes to another member over the link, and what another
//! member's voter sends is answered here.
use super::{
    Machine, TypeConfig, Vote, Voter, submit,
    wire::{self, Append, Appended, Request, Submitted},
};
use crate::{
    link::{Incoming, Link},
    sqlite::Ordered,
    store::{Database, control},
};
use enco_core::NodeId;
use enco_kernel::{StoreError, Unavailable};
use openraft::{
    EmptyNode, Raft, RaftNetworkFactory, RaftNetworkV2,
    errors::{RPCError, ReplicationClosed, StreamingError, Unreachable},
    network::RPCOption,
    raft::{AppendEntriesRequest, AppendResult, SnapshotResponse, VoteRequest, VoteResponse},
    type_config::alias::SnapshotOf,
};
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

/// The other members' voters, each reached over the link.
pub(super) struct Members {
    link: Arc<dyn Link>,
}

impl Members {
    pub(super) fn over(link: Arc<dyn Link>) -> Self {
        Self { link }
    }
}

/// One other member's voter.
pub(super) struct ToMember {
    link: Arc<dyn Link>,
    member: NodeId,
}

impl RaftNetworkFactory<TypeConfig> for Members {
    type Network = ToMember;

    async fn new_client(&mut self, voter: Voter, _: &EmptyNode) -> ToMember {
        ToMember {
            link: self.link.clone(),
            member: voter.node,
        }
    }
}

fn unreached(reason: impl ToString) -> Unreachable<TypeConfig> {
    Unreachable::from_string(reason)
}

impl RaftNetworkV2<TypeConfig> for ToMember {
    type SnapshotData = control::Snapshot;

    async fn append_entries(
        &mut self,
        request: AppendEntriesRequest<TypeConfig>,
        option: RPCOption,
    ) -> Result<AppendResult<TypeConfig>, RPCError<TypeConfig>> {
        let request = Append::fitting(request).map_err(unreached)?;
        let answer = self.link.request(self.member, request);
        let answer = tokio::time::timeout(option.soft_ttl(), answer)
            .await
            .map_err(|_| unreached(format!("member {} did not answer in time", self.member)))?
            .map_err(unreached)?;
        let appended: Appended = wire::decode(&answer).map_err(unreached)?;
        Ok(appended.into())
    }

    /// One member votes, so its voter asks no one; the request has no form on the link.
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
        _: SnapshotOf<TypeConfig, control::Snapshot>,
        _: impl Future<Output = ReplicationClosed> + openraft::OptionalSend + 'static,
        _: RPCOption,
    ) -> Result<SnapshotResponse<TypeConfig>, StreamingError<TypeConfig>> {
        Err(unreached("a snapshot is not sent to another member").into())
    }
}

/// Answer what other members send this one of the control plane, until `stop` or until the
/// link takes no more.
///
/// The loop answers while the host runs, also after this node's voter has stopped: a command
/// handed to a stopped voter is answered `Stopped` rather than met with silence, and an
/// `Append` the stopped voter cannot take is let go unanswered. A request that does not decode
/// is let go unanswered as well: its sender finds no answer and sends again.
pub(super) async fn answer(
    raft: Raft<TypeConfig, Machine>,
    database: Ordered<Database>,
    link: Arc<dyn Link>,
    stop: CancellationToken,
) {
    let answering = async {
        while let Some(incoming) = link.incoming().await {
            answer_one(&raft, &database, incoming).await;
        }
    };
    stop.run_until_cancelled(answering).await;
}

/// Answer `incoming` once.
async fn answer_one(
    raft: &Raft<TypeConfig, Machine>,
    database: &Ordered<Database>,
    incoming: Incoming,
) {
    let request: Request = match wire::decode(incoming.request()) {
        Ok(request) => request,
        Err(error) => {
            tracing::error!(%error, "a request from another member is not one this voter reads");
            return;
        }
    };
    match request {
        Request::Append(append) => match raft.append_entries(append.into()).await {
            Ok(result) => answer_back(incoming, &Appended::from(result)),
            // A voter that cannot take the entries, above all one that has stopped, lets
            // the request go unanswered: its sender finds no answer and sends again.
            Err(error) => tracing::debug!(%error, "an Append of another member was not answered"),
        },
        Request::Submit(command) => {
            // The one write decides the answer, whether this node leads or not: a node that
            // does not lead is refused before anything is written, and answers `Failed`
            // rather than hand the command on. It always answers: a fault met with silence
            // would cost the sender the whole deadline, and nothing was written for one. The
            // answer carries what happened, not this node's words for it: the sender says it
            // of the leader.
            let failed = |error: StoreError| Submitted::Failed {
                reason: error.to_string(),
            };
            let submitted = match submit::needs_deciding(database, &command).await {
                Ok(false) => Submitted::Decided,
                Ok(true) => match submit::write(raft, command).await {
                    Ok(()) => Submitted::Decided,
                    Err(StoreError::ControlPlaneUnavailable(Unavailable::Stopped { reason })) => {
                        Submitted::Stopped { reason }
                    }
                    Err(StoreError::Undecided { reason, .. }) => Submitted::Undecided { reason },
                    Err(error) => failed(error),
                },
                Err(error) => failed(error),
            };
            answer_back(incoming, &submitted);
        }
    }
}

/// Encode `answer` and give it to the request it answers.
fn answer_back(incoming: Incoming, answer: &impl serde::Serialize) {
    match wire::encode(answer) {
        Ok(bytes) => incoming.answer(bytes),
        Err(error) => tracing::error!(%error, "the answer to another member was not encoded"),
    }
}
