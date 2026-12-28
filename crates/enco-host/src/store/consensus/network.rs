//! The replica's transport: what it sends goes to another member over the link, and what
//! another member sends of the control plane is answered here.
//!
//! No request has a time limit of its own. It ends with its answer, or once the link says that the
//! connection is lost or that the other end let go of it; how long entries take to cross says
//! nothing about either.
use super::{
    ReplicaId, TypeConfig, Vote,
    recorder::Recorder,
    replica::Replica,
    wire::{self, Append, Appended, Question, Voted},
};
use crate::{
    link::Unreached,
    store::{control, exchange::Exchange},
};
use enco_core::NodeId;
use enco_kernel::StoreError;
use openraft::{
    EmptyNode, RaftNetworkFactory, RaftNetworkV2,
    errors::{RPCError, RaftError, ReplicationClosed, StreamingError, Unreachable},
    network::RPCOption,
    raft::{
        AppendEntriesRequest, AppendResult, SnapshotResponse, TransferLeaderRequest,
        TransferLeaderResponse, VoteRequest, VoteResponse,
    },
    type_config::alias::SnapshotOf,
};
use serde::{Serialize, de::DeserializeOwned};
use std::sync::Arc;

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

/// The answer of `member`'s replica to `question`.
///
/// An answer this node does not read counts as no answer.
pub(super) async fn ask<T: DeserializeOwned>(
    exchange: &Exchange,
    member: NodeId,
    question: &Question,
) -> Result<T, Unreached> {
    let unanswered = |reason: StoreError| Unreached::Unanswered {
        reason: reason.to_string(),
    };
    let body = wire::encode(question).map_err(unanswered)?;
    let answer = exchange.ask_replica(member, &body).await?;
    wire::decode(&answer).map_err(unanswered)
}

impl ToMember {
    /// The answer of the member's replica to `question`.
    async fn ask<T: DeserializeOwned>(
        &self,
        question: Question,
    ) -> Result<T, Unreachable<TypeConfig>> {
        let answer = ask(&self.exchange, self.member, &question).await;
        answer.map_err(unreached)
    }
}

impl RaftNetworkV2<TypeConfig> for ToMember {
    type SnapshotData = Vec<control::TableWrite>;

    async fn append_entries(
        &mut self,
        request: AppendEntriesRequest<TypeConfig>,
        _: RPCOption,
    ) -> Result<AppendResult<TypeConfig>, RPCError<TypeConfig>> {
        let body = Append::fitting(request).map_err(unreached)?;
        let answer = self.exchange.append(self.member, &body).await;
        let answer = answer.map_err(unreached)?;
        let appended: Appended = wire::decode(&answer).map_err(unreached)?;
        Ok(appended.into())
    }

    async fn vote(
        &mut self,
        request: VoteRequest<TypeConfig>,
        _: RPCOption,
    ) -> Result<VoteResponse<TypeConfig>, RPCError<TypeConfig>> {
        let voted: Voted = self.ask(Question::Vote(request.into())).await?;
        Ok(voted.into())
    }

    /// A member that is not reached is an error here: the trait's own answer would count it as one
    /// that would vote for this replica.
    async fn pre_vote(
        &mut self,
        request: VoteRequest<TypeConfig>,
        _: RPCOption,
    ) -> Result<VoteResponse<TypeConfig>, RPCError<TypeConfig>> {
        let voted: Voted = self.ask(Question::PreVote(request.into())).await?;
        Ok(voted.into())
    }

    /// Why a member cannot lead yet is of no use to the one that asks it, which only asks again
    /// later.
    async fn transfer_leader(
        &mut self,
        request: TransferLeaderRequest<TypeConfig>,
        _: RPCOption,
    ) -> Result<TransferLeaderResponse<TypeConfig>, RPCError<TypeConfig>> {
        let succeeds: Result<(), String> = self.ask(Question::Succeed(request.into())).await?;
        succeeds.map_err(unreached)?;
        Ok(Ok(()))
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

/// What answers the control plane's requests of the other members: this node's replica.
pub(super) struct Answerer {
    replica: Replica,
    recorder: Arc<Recorder>,
}

impl Answerer {
    /// What answers with `replica`, and has `recorder` record the commands it is handed.
    pub(super) fn new(replica: Replica, recorder: Arc<Recorder>) -> Self {
        Self { replica, recorder }
    }

    /// Answer an incoming `Append` body from the leader; none when it goes unanswered.
    ///
    /// A request that does not decode or that a stopped replica cannot take is let go unanswered:
    /// its sender finds no answer and sends again.
    pub(super) async fn append(&self, body: &[u8]) -> Option<Vec<u8>> {
        let append: Append = decoded(body)?;
        let appended = self.replica.raft.append_entries(append.into()).await;
        answered(appended.map(Appended::from))
    }

    /// Answer an incoming [`Question`]; none when it does not decode, or this node's replica has
    /// stopped and cannot answer it.
    ///
    /// A command is answered even then rather than leaving the sender waiting.
    pub(super) async fn answer(&self, body: &[u8]) -> Option<Vec<u8>> {
        let raft = &self.replica.raft;
        match decoded(body)? {
            Question::Submit(command) => encoded(&self.recorder.take(command).await),
            Question::ReadIndex => encoded(&self.replica.read_index().await),
            Question::Vote(candidacy) => {
                let request = VoteRequest::from(candidacy);
                let voted = raft.vote(request.clone()).await;
                answered(self.voted(&request, voted).await)
            }
            Question::PreVote(candidacy) => {
                let request = VoteRequest::from(candidacy);
                let voted = raft.pre_vote(request.clone()).await;
                answered(self.voted(&request, voted).await)
            }
            Question::Succeed(succession) => {
                let succeeds = raft.handle_transfer_leader(succession.into()).await;
                answered(succeeds.map(|succeeds| succeeds.map_err(|refused| refused.to_string())))
            }
        }
    }

    /// How this replica `voted` on `request`; a witness then leads for a moment when only it holds
    /// what the candidate lacks.
    ///
    /// A witness never campaigns by itself. But an entry may be decided by the leader and a witness
    /// alone. When that leader is gone, no full node is elected, for none has the whole log, and
    /// the witness is the only one that can bring it to them. It leads until it has, and steps
    /// down. With a leader in contact this changes nothing: the witness then does not campaign.
    async fn voted(
        &self,
        request: &VoteRequest<TypeConfig>,
        voted: Result<VoteResponse<TypeConfig>, RaftError<TypeConfig>>,
    ) -> Result<Voted, RaftError<TypeConfig>> {
        let voted = voted?;
        let candidate = request.vote.leader_id.node_id.node;
        if self.replica.witness
            && !voted.vote_granted
            && request.last_log_id < voted.last_log_id
            && self.replica.exchange.is_full_node(candidate)
        {
            self.replica.raft.trigger().elect(true).await?;
        }
        Ok(voted.into())
    }
}

/// What the request body `bytes` says; none when it does not decode, which is a defect.
fn decoded<T: DeserializeOwned>(bytes: &[u8]) -> Option<T> {
    wire::decode(bytes)
        .inspect_err(
            |error| tracing::error!(%error, "another member's request is not one this replica reads"),
        )
        .ok()
}

/// What the replica `came_to` as the bytes the link carries; none when it has stopped, so that the
/// sender finds no answer and asks again.
fn answered<T: Serialize, E: std::fmt::Display>(came_to: Result<T, E>) -> Option<Vec<u8>> {
    let answer = came_to
        .inspect_err(|error| tracing::debug!(%error, "another member's request was not answered"))
        .ok()?;
    encoded(&answer)
}

/// `answer` as the bytes the link carries; none when it does not encode.
fn encoded(answer: &impl Serialize) -> Option<Vec<u8>> {
    wire::encode(answer)
        .inspect_err(
            |error| tracing::error!(%error, "the answer to another member was not encoded"),
        )
        .ok()
}
