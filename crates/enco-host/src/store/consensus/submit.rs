//! How a command comes to be decided on this node, whether this node leads the control plane
//! or hands the command to the member that does.
//!
//! The one write is the leader's: it deduplicates by the command's identity, so a command
//! handed again under the same identity is decided once. A member that does not lead sends the
//! command to the leader over the link, again after each pause while no answer settles it, and
//! waits for the decision to reach its own database with the log. A registration is written
//! only where the content it names is held, so a member brings the leader what it lacks.
use super::{Machine, Proposal, TypeConfig, ended, wire};
use crate::{
    link::{DialFailure, LinkStanding, Unreached},
    sqlite::Ordered,
    store::{
        Database, backend,
        content::{Content, Contents, Lacking},
        control, exchange,
    },
};
use enco_core::{CommandId, NodeId};
use enco_kernel::{Leader, NotTaken, Seat, StoreError, Unavailable};
use enco_space::{Command, CommandBody};
use openraft::{Raft, errors::ClientWriteError, impls::ProgressResponder};
use std::{collections::BTreeMap, fmt::Display, time::Duration};

/// How long a member waits for a handed command's decision to reach its own database before it
/// settles the command undecided.
///
/// From the first send of a hand on, nothing more is sent after this. It is far longer than a
/// decision takes over a connection that holds, so an answer of `undecided` means the leader is
/// truly out of reach or down, not merely slow. A member that fetches content asks the members
/// it does not reach for as long.
pub(in crate::store) const DECISION_DEADLINE: Duration = Duration::from_secs(30);

/// How long a member waits before it asks another member again.
///
/// A hand that found no answer may have arrived, so the pause lets a decision of the first
/// attempt reach this node before the next one is sent. A fetch pauses as long before it asks
/// again the members it did not reach.
pub(in crate::store) const RESEND_PAUSE: Duration = Duration::from_secs(1);

/// How many times a member brings the leader content a handed command lacks before it gives
/// the command up.
///
/// The files of a source tree are known to be lacking only once its manifest is there, so a
/// registration takes two rounds; a leader that restarts in between may lack the same content
/// again. Progress cannot be measured by what is still lacking, so the rounds are counted.
const CONTENT_ROUNDS: u32 = 8;

/// Where `command` stands before the control plane writes it, as this node knows.
pub(super) enum Admission {
    /// This node has seen the command decided: nothing is written or sent for it again.
    Decided,
    /// The command names content this node does not hold.
    Lacking(Lacking),
    /// The command waits for its decision, and this node holds all it names.
    Open,
}

/// Where `command` stands before the control plane writes it: the one gate a command passes on
/// every node it is submitted to, and on the leader it is handed to.
///
/// A registration is open only while this node holds every piece of content it names, as
/// [`Contents::lacking`] lists it. Fails for a command too large to enter the log, here as for
/// whoever prepares one, so a member fails fast instead of sending it.
pub(super) async fn admit(
    database: &Ordered<Database>,
    contents: &Contents,
    command: &Command,
) -> Result<Admission, StoreError> {
    let id = command.id;
    let decided = database
        .run(move |database| control::decided(&database.connection, id))
        .await
        .map_err(backend)??;
    if decided.is_some() {
        return Ok(Admission::Decided);
    }
    // What enters the log must reach every member, one entry to a message at the least.
    let bytes = wire::payload_bytes(command)?;
    if bytes > wire::COMMAND_MAX_BYTES {
        return Err(backend(format!(
            "command {id} takes {bytes} bytes, and the control plane takes at most {}",
            wire::COMMAND_MAX_BYTES
        )));
    }
    if let CommandBody::Register(registration) = &command.body
        && let Some(lacking) = contents.lacking(registration).await?
    {
        return Ok(Admission::Lacking(lacking));
    }
    Ok(Admission::Open)
}

/// Write `command` to the control plane as its leader.
///
/// `Ok` only once the database holds the command's decision. What a failure says is what is
/// known to have happened: [`StoreError::ControlPlaneUnavailable`] when the stopped voter took
/// nothing, [`StoreError::Undecided`] when the command may have been taken and no decision
/// appeared, and a fault of this store for everything else, this node not leading included.
pub(super) async fn write(
    raft: &Raft<TypeConfig, Machine>,
    command: Command,
) -> Result<(), StoreError> {
    let id = command.id;
    let (responder, decided) = ProgressResponder::complete_only();
    if let Err(stopped) = raft
        .client_write_ff(Proposal(command), Some(responder))
        .await
    {
        return Err(StoreError::ControlPlaneUnavailable(Unavailable::Stopped {
            reason: stopped.to_string(),
        }));
    }
    match decided.await {
        Ok(Ok(_)) => Ok(()),
        // Its entry was written, then dropped for another leader's, which may still hold it.
        Ok(Err(discarded @ ClientWriteError::LogEntryDiscarded(_))) => Err(StoreError::Undecided {
            command: id,
            reason: discarded.to_string(),
        }),
        // Refused before an entry was written: this node does not lead after all.
        Ok(Err(ClientWriteError::ForwardToLeader(forward))) => Err(backend(format!(
            "this node does not lead the control plane: {forward}"
        ))),
        // Refused before an entry was written, for a fault of the command or the store.
        Ok(Err(refused)) => Err(backend(refused)),
        // The voter let go of the command without an answer, which it does only as it stops.
        Err(_) => Err(StoreError::Undecided {
            command: id,
            reason: ended(raft).await,
        }),
    }
}

/// Why the control plane takes no command from a node seated at `seat` whose link stands with
/// the other members as `links`; none while it takes them.
///
/// A stopped voter takes nothing. One that leads takes this node's commands here. One that
/// follows takes them only while the link connects it with the leader. Whoever shows this
/// beside the standings reads both from one sample of the link.
pub(crate) fn unavailable(
    seat: &Seat,
    links: &BTreeMap<NodeId, LinkStanding>,
) -> Option<Unavailable> {
    match seat {
        Seat::Stopped { reason } => Some(Unavailable::Stopped {
            reason: reason.clone(),
        }),
        Seat::Leads => None,
        Seat::Follows { leader } => out_of_reach(leader, links),
    }
}

/// Why the control plane takes no command from a node that follows `leader` and whose link
/// stands as `links`; none when the two are connected.
///
/// The one reading of the standing for both a handed command that found the leader apart and
/// the status: a failure of version speaks from either end of the pair, everything else only
/// says the leader is not reached.
fn out_of_reach(leader: &Leader, links: &BTreeMap<NodeId, LinkStanding>) -> Option<Unavailable> {
    match links.get(&leader.node) {
        Some(LinkStanding::Connected) => None,
        Some(
            LinkStanding::Dialing {
                failed: Some(DialFailure::SpaceVersion { ours, theirs }),
            }
            | LinkStanding::Awaited {
                failed: Some(DialFailure::SpaceVersion { ours, theirs }),
            },
        ) => Some(Unavailable::SpaceVersion {
            leader: leader.name.clone(),
            ours: ours.0,
            theirs: theirs.0,
        }),
        _ => Some(Unavailable::Unreached {
            leader: leader.name.clone(),
        }),
    }
}

/// How one hand of a command to the leader came out, short of a failure.
enum Handed {
    /// Its decision is in this node's database.
    Decided,
    /// The leader took nothing, for it lacks this content the command names.
    Lacking(Vec<Content>),
}

impl super::Consensus {
    /// Hand `command` to `leader` over the link, and wait until its decision is in this node's
    /// database.
    ///
    /// `Ok` only once the decision is applied here. While no answer settles the command it is
    /// sent again under the same identity, which the leader's write deduplicates. What a
    /// failure says is what is known to have happened, and nothing is sent any more once the
    /// deadline has passed.
    ///
    /// When the leader lacks content the command names, this node brings it and hands the
    /// command again. That answer proves the leader took no send of the command before it, so
    /// each hand has the deadline anew, and the time the content takes is outside it.
    pub(super) async fn hand(&self, leader: &Leader, command: Command) -> Result<(), StoreError> {
        let id = command.id;
        // Encoded once; each send clones the bytes.
        let request = wire::encode_submit(&command)?;
        let mut rounds = 0;
        loop {
            let lacking = match self.hand_once(leader, id, &request).await? {
                Handed::Decided => return Ok(()),
                Handed::Lacking(lacking) => lacking,
            };
            if rounds == CONTENT_ROUNDS {
                return Err(StoreError::LeaderTookNothing {
                    leader: leader.name.clone(),
                    cause: NotTaken::Lacking { rounds },
                });
            }
            rounds += 1;
            self.bring(leader, id, &lacking).await?;
        }
    }

    /// Hand the command `id`, encoded as `request`, to `leader` until it is decided here or the
    /// leader answers what it lacks, for at most the deadline.
    async fn hand_once(
        &self,
        leader: &Leader,
        id: CommandId,
        request: &[u8],
    ) -> Result<Handed, StoreError> {
        let decided_here = self.decided_here(id);
        let settled = self.settle_handed(leader, id, request);
        let deadline = async {
            tokio::time::sleep(DECISION_DEADLINE).await;
            StoreError::Undecided {
                command: id,
                reason: format!(
                    "no decision reached this node within {}s",
                    DECISION_DEADLINE.as_secs()
                ),
            }
        };
        tokio::select! {
            biased;
            decided = decided_here => decided.map(|()| Handed::Decided),
            settled = settled => settled.map(Handed::Lacking),
            deadline = deadline => Err(deadline),
        }
    }

    /// Bring `leader` each of `content` for the command `id`, from this node's own.
    ///
    /// Fails with [`Content::missing`] for content this node does not hold. A put that fails
    /// is a send of the command that failed before the leader took anything: with no connection
    /// to the leader this fails as a hand that finds it apart does, and otherwise it pauses as
    /// a resend does and returns, for the command to be handed again.
    async fn bring(
        &self,
        leader: &Leader,
        id: CommandId,
        content: &[Content],
    ) -> Result<(), StoreError> {
        for &item in content {
            let bytes = self.contents.get(item).await?;
            let put = exchange::put(self.link.as_ref(), leader.node, id, item.kind, &bytes).await;
            if let Err(unreached) = put {
                if unreached == Unreached::Apart
                    && let Some(unavailable) = out_of_reach(leader, &self.link.standings())
                {
                    return Err(StoreError::ControlPlaneUnavailable(unavailable));
                }
                tokio::time::sleep(RESEND_PAUSE).await;
                return Ok(());
            }
        }
        Ok(())
    }

    /// Resolve once this node's database holds the decision of the command `id`, re-read after
    /// each change of what the voter applied.
    ///
    /// `applied` was subscribed before the first send: a decision applied between the send and
    /// the read is not missed. When the publisher is gone with the store the decision cannot
    /// be read here any more, and this waits for the deadline to settle the command.
    async fn decided_here(&self, id: CommandId) -> Result<(), StoreError> {
        let mut applied = self.applied.clone();
        loop {
            applied.borrow_and_update();
            let decision = self
                .database
                .run(move |database| control::decided(&database.connection, id))
                .await
                .map_err(backend)??;
            if decision.is_some() {
                return Ok(());
            }
            if applied.changed().await.is_err() {
                std::future::pending::<()>().await;
            }
        }
    }

    /// Send the handed command `id` as `request` to `leader`, again after each pause while no
    /// answer settles it.
    ///
    /// It resolves with the failure that settles the command, or with what the leader lacks.
    /// An answer of `decided` never resolves: the decision reaches this node with the log, and
    /// `decided_here` ends the command. `may_have_arrived` tracks whether an attempt may have
    /// reached the leader, since a later answer that the leader took nothing only proves
    /// nothing happened when none did.
    async fn settle_handed(
        &self,
        leader: &Leader,
        id: CommandId,
        request: &[u8],
    ) -> Result<Vec<Content>, StoreError> {
        // What the leader answered leaves the command undecided. The reason is said of the
        // leader, by name: what it gives has no subject of its own.
        let undecided = |answer: &dyn Display| StoreError::Undecided {
            command: id,
            reason: format!("{} answered: {answer}", leader.name),
        };
        // The leader took nothing of this send; one before it may still have arrived.
        let took_nothing = |earlier_may_have_arrived: bool, cause: NotTaken| {
            if earlier_may_have_arrived {
                return undecided(&cause);
            }
            StoreError::LeaderTookNothing {
                leader: leader.name.clone(),
                cause,
            }
        };
        let mut may_have_arrived = false;
        loop {
            let answer = self.link.request(leader.node, request.to_vec()).await;
            match answer {
                Ok(bytes) => match wire::decode::<wire::Submitted>(&bytes) {
                    Ok(wire::Submitted::Decided) => std::future::pending::<()>().await,
                    Ok(wire::Submitted::Lacking { content }) => return Ok(content),
                    Ok(wire::Submitted::Stopped { reason }) => {
                        return Err(took_nothing(may_have_arrived, NotTaken::Stopped { reason }));
                    }
                    Ok(wire::Submitted::Undecided { reason }) => return Err(undecided(&reason)),
                    Ok(wire::Submitted::Failed { reason }) => {
                        return Err(took_nothing(may_have_arrived, NotTaken::Failed { reason }));
                    }
                    // An answer that does not decode counts as unanswered.
                    Err(_) => {
                        may_have_arrived = true;
                        tokio::time::sleep(RESEND_PAUSE).await;
                    }
                },
                Err(Unreached::Apart) if !may_have_arrived => {
                    match out_of_reach(leader, &self.link.standings()) {
                        Some(unavailable) => {
                            return Err(StoreError::ControlPlaneUnavailable(unavailable));
                        }
                        // The link holds a connection again: nothing was sent for a state the
                        // link had not caught up with, so send again at once.
                        None => tokio::task::yield_now().await,
                    }
                }
                Err(Unreached::Apart) | Err(Unreached::Unanswered { .. }) => {
                    may_have_arrived = true;
                    tokio::time::sleep(RESEND_PAUSE).await;
                }
            }
        }
    }
}
