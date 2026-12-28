//! The shapes this replica's Raft values are written in, in its tables and to other members.
//!
//! The shapes are this store's own, so neither format follows a serialization that openraft
//! chooses.
use super::{LogId, Proposal, ReplicaId, TypeConfig, Vote};
use enco_space::Command;
use openraft::{
    EntryPayload, Membership,
    type_config::alias::{EntryPayloadOf, LeaderIdOf, MembershipOf},
    vote::RaftLeaderId,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// A position in the log: an index, with the term and leader that wrote the entry there.
#[derive(Serialize, Deserialize)]
pub(super) struct LogPosition {
    pub(super) term: u64,
    pub(super) leader: ReplicaId,
    pub(super) index: u64,
}

impl From<&LogId> for LogPosition {
    fn from(id: &LogId) -> Self {
        let leader = id.committed_leader_id();
        Self {
            term: leader.term,
            leader: leader.node_id.clone(),
            index: id.index(),
        }
    }
}

impl From<LogPosition> for LogId {
    fn from(position: LogPosition) -> Self {
        let leader = LeaderIdOf::<TypeConfig>::new(position.term, position.leader);
        Self::new(leader, position.index)
    }
}

/// The vote this replica last saved, and whether a quorum granted it.
#[derive(Serialize, Deserialize)]
pub(super) struct Ballot {
    term: u64,
    candidate: ReplicaId,
    granted: bool,
}

impl From<&Vote> for Ballot {
    fn from(vote: &Vote) -> Self {
        Self {
            term: vote.leader_id.term,
            candidate: vote.leader_id.node_id.clone(),
            granted: vote.committed,
        }
    }
}

impl From<Ballot> for Vote {
    fn from(ballot: Ballot) -> Self {
        Self {
            leader_id: LeaderIdOf::<TypeConfig>::new(ballot.term, ballot.candidate),
            committed: ballot.granted,
        }
    }
}

/// The Raft group: the voters of each configuration in force, and the learners.
#[derive(Serialize, Deserialize)]
pub(super) struct Group {
    voters: Vec<BTreeSet<ReplicaId>>,
    learners: BTreeSet<ReplicaId>,
}

impl From<&MembershipOf<TypeConfig>> for Group {
    fn from(membership: &MembershipOf<TypeConfig>) -> Self {
        Self {
            voters: membership.get_joint_config().clone(),
            learners: membership.non_write_voter_ids().collect(),
        }
    }
}

impl From<Group> for MembershipOf<TypeConfig> {
    fn from(group: Group) -> Self {
        Membership::new_with_defaults(group.voters, group.learners)
    }
}

/// What an entry carries.
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(super) enum Payload {
    Blank,
    Command(Box<Command>),
    Membership(Group),
}

impl From<&EntryPayloadOf<TypeConfig>> for Payload {
    fn from(payload: &EntryPayloadOf<TypeConfig>) -> Self {
        match payload {
            EntryPayload::Blank => Self::Blank,
            EntryPayload::Normal(proposal) => Self::Command(Box::new(proposal.command().clone())),
            EntryPayload::Membership(membership) => Self::Membership(membership.into()),
        }
    }
}

impl From<Payload> for EntryPayloadOf<TypeConfig> {
    fn from(payload: Payload) -> Self {
        match payload {
            Payload::Blank => Self::Blank,
            Payload::Command(command) => Self::Normal(Proposal::logged(command)),
            Payload::Membership(group) => Self::Membership(group.into()),
        }
    }
}
