//! The voter's transport: what it sends goes to another member over the link, and what another
//! member's voter sends is answered here.
use super::{
    Machine, TypeConfig, Vote, Voter,
    wire::{self, Append, Appended},
};
use crate::{
    link::{Incoming, Link},
    store::control,
};
use enco_core::NodeId;
use openraft::{
    EmptyNode, Raft, RaftNetworkFactory, RaftNetworkV2,
    errors::{RPCError, RaftError, ReplicationClosed, StreamingError, Unreachable},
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

/// Answer what other members' voters send this one, until `stop`, or until the link takes no
/// more or the voter has stopped.
///
/// A request is answered once the voter has taken its entries. One that does not decode, and
/// one the voter cannot take, is let go of unanswered: its sender finds no answer and sends
/// again.
pub(super) async fn answer(
    raft: Raft<TypeConfig, Machine>,
    link: Arc<dyn Link>,
    stop: CancellationToken,
) {
    let answering = async {
        while let Some(incoming) = link.incoming().await {
            if let Err(stopped) = answer_one(&raft, incoming).await {
                tracing::error!(%stopped, "the voter stopped with another member's request in hand");
                return;
            }
        }
    };
    stop.run_until_cancelled(answering).await;
}

/// Answer `incoming`; fails only when the voter has stopped.
async fn answer_one(
    raft: &Raft<TypeConfig, Machine>,
    incoming: Incoming,
) -> Result<(), RaftError<TypeConfig>> {
    let append: Append = match wire::decode(incoming.request()) {
        Ok(append) => append,
        Err(error) => {
            tracing::error!(%error, "a request from another member is not one this voter reads");
            return Ok(());
        }
    };
    let appended = Appended::from(raft.append_entries(append.into()).await?);
    match wire::encode(&appended) {
        Ok(answer) => incoming.answer(answer),
        Err(error) => tracing::error!(%error, "the answer to another member was not encoded"),
    }
    Ok(())
}
