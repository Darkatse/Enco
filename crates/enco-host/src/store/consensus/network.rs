//! The voter's transport: what it sends goes to another member over the link, and what another
//! member sends of the control plane is answered here.
use super::{
    Machine, TypeConfig, Vote, Voter,
    submit::{self, Admission},
    wire::{self, Append, Appended, Request, Submitted},
};
use crate::{
    link::Link,
    sqlite::Ordered,
    store::{Database, content::Contents, control},
};
use enco_core::NodeId;
use enco_kernel::{StoreError, Unavailable};
use enco_space::Command;
use openraft::{
    EmptyNode, Raft, RaftNetworkFactory, RaftNetworkV2,
    errors::{RPCError, ReplicationClosed, StreamingError, Unreachable},
    network::RPCOption,
    raft::{AppendEntriesRequest, AppendResult, SnapshotResponse, VoteRequest, VoteResponse},
    type_config::alias::SnapshotOf,
};
use std::sync::Arc;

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

/// What answers the control plane's requests of the other members: this node's voter, and the
/// gate a handed command passes before it is written.
pub(in crate::store) struct Answerer {
    raft: Raft<TypeConfig, Machine>,
    database: Ordered<Database>,
    contents: Arc<Contents>,
}

impl Answerer {
    pub(super) fn new(
        raft: Raft<TypeConfig, Machine>,
        database: Ordered<Database>,
        contents: Arc<Contents>,
    ) -> Self {
        Self {
            raft,
            database,
            contents,
        }
    }

    /// The answer to the control plane's request `request`; none when it goes unanswered.
    ///
    /// This answers while the host runs, also after this node's voter has stopped: a command
    /// handed to a stopped voter is answered `Stopped` rather than met with silence, and an
    /// `Append` the stopped voter cannot take is let go unanswered. A request that does not
    /// decode is let go unanswered as well: its sender finds no answer and sends again.
    pub(in crate::store) async fn answer(&self, request: &[u8]) -> Option<Vec<u8>> {
        let request: Request = match wire::decode(request) {
            Ok(request) => request,
            Err(error) => {
                tracing::error!(%error, "a request from another member is not one this voter reads");
                return None;
            }
        };
        match request {
            Request::Append(append) => match self.raft.append_entries(append.into()).await {
                Ok(result) => encoded(&Appended::from(result)),
                // A voter that cannot take the entries, above all one that has stopped, lets
                // the request go unanswered: its sender finds no answer and sends again.
                Err(error) => {
                    tracing::debug!(%error, "an Append of another member was not answered");
                    None
                }
            },
            Request::Submit(command) => encoded(&self.submitted(command).await),
        }
    }

    /// How the command handed to this node came out.
    ///
    /// The one gate and the one write decide the answer, whether this node leads or not: a
    /// node that does not lead is refused before anything is written, and answers `Failed`
    /// rather than hand the command on. It always answers: a fault met with silence would cost
    /// the sender the whole deadline, and nothing was written for one. The answer carries what
    /// happened, not this node's words for it: the sender says it of the leader.
    async fn submitted(&self, command: Command) -> Submitted {
        let failed = |error: StoreError| Submitted::Failed {
            reason: error.to_string(),
        };
        match submit::admit(&self.database, &self.contents, &command).await {
            Ok(Admission::Decided) => Submitted::Decided,
            Ok(Admission::Lacking(lacking)) => Submitted::Lacking {
                content: lacking.into_content(),
            },
            Ok(Admission::Open) => match submit::write(&self.raft, command).await {
                Ok(()) => Submitted::Decided,
                Err(StoreError::ControlPlaneUnavailable(Unavailable::Stopped { reason })) => {
                    Submitted::Stopped { reason }
                }
                Err(StoreError::Undecided { reason, .. }) => Submitted::Undecided { reason },
                Err(error) => failed(error),
            },
            Err(error) => failed(error),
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
