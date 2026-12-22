//! How a command comes to be decided on this node, whether this node leads the control plane
//! or hands the command to the member that does.
//!
//! The one write is the leader's: it deduplicates by the command's identity, so a command
//! handed again under the same identity is decided once. A member that does not lead sends the
//! command to the leader over the link, again after each pause while no answer settles it, and
//! waits for the decision to reach its own database with the log. A registration is written
//! only where the content it names is held, so a member brings the leader what it lacks.
use super::{
    Machine, Proposal, TypeConfig, ended,
    group::{self, Alignment},
    wire,
};
use crate::{
    link::{Apart, DialFailure, LinkState, Unreached},
    sqlite::Ordered,
    store::{
        BackendResult, Database,
        content::{Content, Contents, Lacking},
        control,
    },
};
use enco_core::{CommandId, NodeId, NodeRef};
use enco_kernel::{ControlError, NotTaken, StoreError, SubmitError, Unavailable};
use enco_space::Command;
use openraft::{Raft, errors::ClientWriteError, impls::ProgressResponder};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Display,
    time::Duration,
};
use tokio::time::Instant;

/// How long a member waits for a handed command's decision to reach its own database before it
/// settles the command with its decision unknown.
///
/// From the first send of a hand on, nothing more is sent after this. It is far longer than a
/// decision takes over a connection that holds, so a command that takes this long met a leader out
/// of reach or down, or a replica here that stopped, and not a slow one.
pub(super) const DECISION_DEADLINE: Duration = Duration::from_secs(30);

/// How long a member waits before it sends a handed command or a piece of its content to the
/// leader again.
///
/// A hand that found no answer may have arrived, so the pause lets a decision of the first
/// attempt reach this node before the next one is sent.
const RESEND_PAUSE: Duration = Duration::from_secs(1);

/// How long a handoff may last, from the leader's first answer that it lacks content a handed
/// command names.
///
/// For that long this node brings the leader content, and waits for it while it is out of
/// reach. That is to outlast a connection that drops and a leader that restarts in between,
/// which then lacks anew the artifacts it had taken.
const HANDOFF_DEADLINE: Duration = Duration::from_secs(30);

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
        .run(move |database| control::is_decided(&database.connection, id))
        .await
        .backend()??;
    if decided {
        return Ok(Admission::Decided);
    }
    // What enters the log must reach every member, one entry to a message at the least.
    let bytes = wire::payload_bytes(command)?;
    if bytes > wire::COMMAND_MAX_BYTES {
        return Err(StoreError::backend(format!(
            "command {id} takes {bytes} bytes, and the control plane takes at most {}",
            wire::COMMAND_MAX_BYTES
        )));
    }
    if let Some(lacking) = contents.lacking(command).await? {
        return Ok(Admission::Lacking(lacking));
    }
    Ok(Admission::Open)
}

/// Write `command` to the control plane as its leader.
///
/// `Ok` only once the database holds the command's decision. For a command that changes the
/// members, the Raft group is brought into step before this returns, so a node that joined takes
/// the log at once; when a stop cuts that short, the next start does it, and the result is the
/// decision all the same. What a failure says is what is known to have happened:
/// [`ControlError::Unavailable`] when the stopped replica took nothing,
/// [`ControlError::DecisionUnknown`] when the command may have been taken and no decision appeared,
/// and a fault of this store for everything else, this node not leading included.
pub(super) async fn write(
    raft: &Raft<TypeConfig, Machine>,
    alignment: &Alignment,
    command: Command,
) -> Result<(), SubmitError> {
    let id = command.id;
    let changes_members = group::changes_members(&command);
    let (responder, decided) = ProgressResponder::complete_only();
    if let Err(stopped) = raft
        .client_write_ff(Proposal(command), Some(responder))
        .await
    {
        return Err(ControlError::Unavailable(Unavailable::Stopped {
            reason: stopped.to_string(),
        })
        .into());
    }
    match decided.await {
        Ok(Ok(_)) => {
            if changes_members {
                alignment.after_decision().await;
            }
            Ok(())
        }
        // Its entry was written, then dropped for another leader's, which may still hold it.
        Ok(Err(discarded @ ClientWriteError::LogEntryDiscarded(_))) => {
            Err(ControlError::DecisionUnknown {
                command: id,
                reason: discarded.to_string(),
            }
            .into())
        }
        // Refused before an entry was written: this node does not lead after all.
        Ok(Err(ClientWriteError::ForwardToLeader(forward))) => Err(StoreError::backend(format!(
            "this node does not lead the control plane: {forward}"
        ))
        .into()),
        // Refused before an entry was written, for a fault of the command or the store.
        Ok(Err(refused)) => Err(StoreError::backend(refused).into()),
        // The replica let go of the command without an answer, which it does only as it stops.
        Err(_) => Err(ControlError::DecisionUnknown {
            command: id,
            reason: ended(raft).await,
        }
        .into()),
    }
}

/// Where a command of this node to the Space's control plane is decided now.
///
/// It is this node's own, and differs between members that hold the same control plane. The
/// store knows it by itself. Whether a command handed to the member that leads gets there is
/// for the link to say, and both together give [`Unavailable`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Seat {
    /// This node's replica stopped after a failure; it takes and applies nothing until the host
    /// restarts.
    Stopped {
        /// Why it stopped.
        reason: String,
    },
    /// This node leads the control plane: its commands are decided here.
    Leads,
    /// Another member leads: this node hands its commands to it over the link.
    Follows {
        /// The member that leads.
        leader: NodeRef,
    },
}

/// Why the control plane takes no command from a node seated at `seat` whose link stands with
/// the other members as `links`; none while it takes them.
///
/// A stopped replica takes nothing. One that leads takes this node's commands here. One that
/// follows takes them only while the link connects it with the leader. Whoever shows this
/// beside the link states reads both from one sample of the link.
pub(super) fn unavailable(seat: &Seat, links: &BTreeMap<NodeId, LinkState>) -> Option<Unavailable> {
    match seat {
        Seat::Stopped { reason } => Some(Unavailable::Stopped {
            reason: reason.clone(),
        }),
        Seat::Leads => None,
        Seat::Follows { leader } => out_of_reach(leader, links),
    }
}

/// Why the control plane takes no command from a node that follows `leader`, read against
/// `links`; none when the two are connected.
fn out_of_reach(leader: &NodeRef, links: &BTreeMap<NodeId, LinkState>) -> Option<Unavailable> {
    match links.get(&leader.id) {
        Some(LinkState::Connected) => None,
        Some(LinkState::Apart(apart)) => Some(leader_apart(leader, Some(apart))),
        None => Some(leader_apart(leader, None)),
    }
}

/// Why the control plane takes no command from a node that follows `leader` and holds no
/// connection with it.
///
/// `apart` is how the link stands apart from the leader, none when it has not met it. This is
/// the one reading of it, for both a handed command that found the leader apart and the status:
/// a failure of Space version speaks from either end of the pair, everything else only says the
/// leader is not reached.
fn leader_apart(leader: &NodeRef, apart: Option<&Apart>) -> Unavailable {
    match apart {
        Some(
            Apart::Dialing {
                failed: Some(DialFailure::SpaceVersion { ours, theirs }),
            }
            | Apart::Awaited {
                failed: Some(DialFailure::SpaceVersion { ours, theirs }),
            },
        ) => Unavailable::SpaceVersion {
            leader: leader.name.clone(),
            ours: ours.0,
            theirs: theirs.0,
        },
        _ => Unavailable::Unreached {
            leader: leader.name.clone(),
        },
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
    /// failure says is what is known to have happened.
    ///
    /// A leader that answers that it lacks content the command names took nothing, and a
    /// handoff begins: this node brings it that content and hands the command again, for as
    /// long as the leader answers so. A source manifest goes with every file it lists, so a
    /// handoff that nothing interrupts takes one pass. Until [`HANDOFF_DEADLINE`] a leader out
    /// of reach is waited for. At the deadline bringing stops, and the command fails as one
    /// of which nothing happened: with [`ControlError::Unavailable`] when the leader is out of
    /// reach, and otherwise with [`NotTaken::Lacking`].
    pub(super) async fn hand(&self, leader: &NodeRef, command: Command) -> Result<(), SubmitError> {
        let id = command.id;
        // Encoded once; each send frames the body with the submit tag.
        let body = wire::encode(&command)?;
        let mut lacking = match self.hand_once(leader, id, &body, None).await? {
            Handed::Decided => return Ok(()),
            Handed::Lacking(lacking) => lacking,
        };
        let deadline = Instant::now() + HANDOFF_DEADLINE;
        loop {
            let content = self.contents.to_bring(&command, &lacking).await?;
            // Bringing sends content alone and nothing of the command, so it is cut at the
            // deadline: the command stays where the leader's last answer left it. A leader
            // that answers past the deadline that it still lacks content ends here too.
            match tokio::time::timeout_at(deadline, self.bring(leader, id, &content)).await {
                Ok(brought) => brought?,
                Err(_) => {
                    return Err(match out_of_reach(leader, &self.exchange.states()) {
                        Some(unavailable) => ControlError::Unavailable(unavailable),
                        None => ControlError::LeaderTookNothing {
                            leader: leader.name.clone(),
                            cause: NotTaken::Lacking,
                        },
                    }
                    .into());
                }
            }
            lacking = match self.hand_once(leader, id, &body, Some(deadline)).await? {
                Handed::Decided => return Ok(()),
                Handed::Lacking(lacking) => lacking,
            };
        }
    }

    /// Hand the command `id`, encoded as `request`, to `leader` until it is decided here or the
    /// leader answers what it lacks, for at most [`DECISION_DEADLINE`].
    ///
    /// `apart_until` is as [`Self::settle_handed`] takes it.
    async fn hand_once(
        &self,
        leader: &NodeRef,
        id: CommandId,
        request: &[u8],
        apart_until: Option<Instant>,
    ) -> Result<Handed, SubmitError> {
        let decided_here = self.decided_here(id);
        let settled = self.settle_handed(leader, id, request, apart_until);
        let deadline = async {
            tokio::time::sleep(DECISION_DEADLINE).await;
            ControlError::DecisionUnknown {
                command: id,
                reason: format!("timed out after {}s", DECISION_DEADLINE.as_secs()),
            }
        };
        tokio::select! {
            biased;
            decided = decided_here => decided.map(|()| Handed::Decided).map_err(SubmitError::Store),
            settled = settled => settled.map(Handed::Lacking).map_err(SubmitError::Control),
            deadline = deadline => Err(deadline.into()),
        }
    }

    /// Bring `leader` each of `content` for the command `id`, from this node's own.
    ///
    /// Fails with [`Content::missing`] for content this node does not hold. A put that fails is
    /// tried again after each pause until the leader stores it; the caller bounds how long
    /// bringing may wait.
    async fn bring(
        &self,
        leader: &NodeRef,
        id: CommandId,
        content: &BTreeSet<Content>,
    ) -> Result<(), StoreError> {
        for &item in content {
            let bytes = self.contents.get(item).await?;
            while self
                .exchange
                .put(leader.id, id, item.kind, &bytes)
                .await
                .is_err()
            {
                tokio::time::sleep(RESEND_PAUSE).await;
            }
        }
        Ok(())
    }

    /// Resolve once this node's database holds the decision of the command `id`, re-read after
    /// each change of what the replica applied.
    ///
    /// `applied` was subscribed before the first send: a decision applied between the send and
    /// the read is not missed. When the publisher is gone with the store the decision cannot
    /// be read here any more, and this waits for the deadline to settle the command.
    async fn decided_here(&self, id: CommandId) -> Result<(), StoreError> {
        let mut applied = self.applied.clone();
        loop {
            applied.borrow_and_update();
            let decided = self
                .database
                .run(move |database| control::is_decided(&database.connection, id))
                .await
                .backend()??;
            if decided {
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
    ///
    /// A leader out of reach before any attempt may have arrived settles the command as
    /// unavailable. Until `apart_until`, when one is given, it is tried again after each pause
    /// instead: a handoff waits for a leader that dropped or restarts.
    async fn settle_handed(
        &self,
        leader: &NodeRef,
        id: CommandId,
        request: &[u8],
        apart_until: Option<Instant>,
    ) -> Result<Vec<Content>, ControlError> {
        // What the leader answered leaves the decision unknown. The reason is said of the leader,
        // by name: what it gives has no subject of its own.
        let unknown = |answer: &dyn Display| ControlError::DecisionUnknown {
            command: id,
            reason: format!("{} answered: {answer}", leader.name),
        };
        // The leader took nothing of this send; one before it may still have arrived.
        let took_nothing = |earlier_may_have_arrived: bool, cause: NotTaken| {
            if earlier_may_have_arrived {
                return unknown(&cause);
            }
            ControlError::LeaderTookNothing {
                leader: leader.name.clone(),
                cause,
            }
        };
        let mut may_have_arrived = false;
        loop {
            let answer = self.exchange.submit(leader.id, request).await;
            match answer {
                Ok(bytes) => match wire::decode::<wire::Submitted>(&bytes) {
                    Ok(wire::Submitted::Decided) => std::future::pending::<()>().await,
                    Ok(wire::Submitted::Lacking { content }) => return Ok(content),
                    Ok(wire::Submitted::Stopped { reason }) => {
                        return Err(took_nothing(may_have_arrived, NotTaken::Stopped { reason }));
                    }
                    Ok(wire::Submitted::DecisionUnknown { reason }) => {
                        return Err(unknown(&reason));
                    }
                    Ok(wire::Submitted::Failed { reason }) => {
                        return Err(took_nothing(may_have_arrived, NotTaken::Failed { reason }));
                    }
                    // An answer that does not decode counts as unanswered.
                    Err(_) => {
                        may_have_arrived = true;
                        tokio::time::sleep(RESEND_PAUSE).await;
                    }
                },
                Err(Unreached::Apart(apart)) if !may_have_arrived => {
                    let unavailable = leader_apart(leader, apart.as_ref());
                    let Some(until) = apart_until.filter(|until| Instant::now() < *until) else {
                        return Err(ControlError::Unavailable(unavailable));
                    };
                    tokio::time::sleep_until((Instant::now() + RESEND_PAUSE).min(until)).await;
                }
                Err(Unreached::Apart(_)) | Err(Unreached::Unanswered { .. }) => {
                    may_have_arrived = true;
                    tokio::time::sleep(RESEND_PAUSE).await;
                }
            }
        }
    }
}
