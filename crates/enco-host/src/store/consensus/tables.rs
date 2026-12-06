//! The two tables this member's Raft log and state are kept in, and the shapes of their values.
//!
//! The shapes are this store's own, so the format in the database follows no serialization that
//! openraft chooses. No function here commits: the caller opens a transaction where several
//! must commit together.
use super::{Entry, LogId, Member, Proposal, StoredMembership, TypeConfig, Vote};
use crate::sqlite::{document, optional_document, unsigned};
use crate::store::{backend, encode, signed};
use enco_kernel::StoreError;
use enco_space::Command;
use openraft::{
    EntryPayload, Membership,
    type_config::alias::{EntryPayloadOf, LeaderIdOf, MembershipOf},
    vote::RaftLeaderId,
};
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{collections::BTreeSet, ops::Bound};

/// A position in the log: an index, with the term and leader that wrote the entry there.
#[derive(Serialize, Deserialize)]
struct LogPosition {
    term: u64,
    leader: Member,
    index: u64,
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

/// The vote this member last cast, and whether a quorum granted it.
#[derive(Serialize, Deserialize)]
struct Ballot {
    term: u64,
    candidate: Member,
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

/// The members of the group: the voters of each configuration in force, and the learners.
#[derive(Serialize, Deserialize)]
struct Members {
    voters: Vec<BTreeSet<Member>>,
    learners: BTreeSet<Member>,
}

impl From<&MembershipOf<TypeConfig>> for Members {
    fn from(membership: &MembershipOf<TypeConfig>) -> Self {
        Self {
            voters: membership.get_joint_config().clone(),
            learners: membership.non_write_voter_ids().collect(),
        }
    }
}

impl From<Members> for MembershipOf<TypeConfig> {
    fn from(members: Members) -> Self {
        Membership::new_with_defaults(members.voters, members.learners)
    }
}

/// A membership in force, and the position of the entry that set it.
#[derive(Serialize, Deserialize)]
struct MembersInForce {
    since: Option<LogPosition>,
    members: Members,
}

/// What an entry carries.
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Payload {
    Blank,
    Command(Box<Command>),
    Membership(Members),
}

impl From<&EntryPayloadOf<TypeConfig>> for Payload {
    fn from(payload: &EntryPayloadOf<TypeConfig>) -> Self {
        match payload {
            EntryPayload::Blank => Self::Blank,
            EntryPayload::Normal(Proposal(command)) => Self::Command(Box::new(command.clone())),
            EntryPayload::Membership(membership) => Self::Membership(membership.into()),
        }
    }
}

impl From<Payload> for EntryPayloadOf<TypeConfig> {
    fn from(payload: Payload) -> Self {
        match payload {
            Payload::Blank => Self::Blank,
            Payload::Command(command) => Self::Normal(Proposal(*command)),
            Payload::Membership(members) => Self::Membership(members.into()),
        }
    }
}

fn state<T: DeserializeOwned>(
    connection: &Connection,
    column: &str,
) -> Result<Option<T>, StoreError> {
    connection
        .query_row(
            &format!("SELECT {column} FROM consensus_state"),
            [],
            |row| optional_document(row, 0),
        )
        .map_err(backend)
}

fn set_state<T: Serialize>(
    connection: &Connection,
    column: &str,
    value: Option<&T>,
) -> Result<(), StoreError> {
    let value = value.map(encode).transpose()?;
    connection
        .execute(&format!("UPDATE consensus_state SET {column} = ?"), [value])
        .map_err(backend)?;
    Ok(())
}

/// The vote this member last saved; none before its first.
pub(super) fn vote(connection: &Connection) -> Result<Option<Vote>, StoreError> {
    Ok(state::<Ballot>(connection, "vote")?.map(Vote::from))
}

pub(super) fn save_vote(connection: &Connection, vote: &Vote) -> Result<(), StoreError> {
    set_state(connection, "vote", Some(&Ballot::from(vote)))
}

/// The last entry removed from the front of the log; none while the log starts at its beginning.
pub(super) fn purged(connection: &Connection) -> Result<Option<LogId>, StoreError> {
    Ok(state::<LogPosition>(connection, "purged")?.map(LogId::from))
}

/// The last entry the state machine applied; none before the first.
pub(super) fn applied(connection: &Connection) -> Result<Option<LogId>, StoreError> {
    Ok(state::<LogPosition>(connection, "applied")?.map(LogId::from))
}

pub(super) fn set_applied(
    connection: &Connection,
    applied: Option<&LogId>,
) -> Result<(), StoreError> {
    set_state(
        connection,
        "applied",
        applied.map(LogPosition::from).as_ref(),
    )
}

/// The membership the state machine has applied; the empty one before the first.
pub(super) fn membership(connection: &Connection) -> Result<StoredMembership, StoreError> {
    let in_force = state::<MembersInForce>(connection, "membership")?;
    Ok(in_force.map_or_else(StoredMembership::default, |in_force| {
        StoredMembership::new(in_force.since.map(LogId::from), in_force.members.into())
    }))
}

pub(super) fn set_membership(
    connection: &Connection,
    membership: &StoredMembership,
) -> Result<(), StoreError> {
    // No membership yet is the absent value, never a stored empty one.
    let in_force = (*membership != StoredMembership::default()).then(|| MembersInForce {
        since: membership.log_id().as_ref().map(LogPosition::from),
        members: membership.membership().into(),
    });
    set_state(connection, "membership", in_force.as_ref())
}

fn log_id(row: &Row<'_>) -> rusqlite::Result<LogId> {
    Ok(LogId::from(LogPosition {
        index: unsigned(row, 0)?,
        term: unsigned(row, 1)?,
        leader: document(row, 2)?,
    }))
}

/// The last entry in the log; none when it holds no entry.
pub(super) fn last(connection: &Connection) -> Result<Option<LogId>, StoreError> {
    connection
        .query_row(
            "SELECT log_index, term, leader FROM consensus_log ORDER BY log_index DESC LIMIT 1",
            [],
            log_id,
        )
        .optional()
        .map_err(backend)
}

/// The entries whose index is in `range`, in order.
pub(super) fn entries(
    connection: &Connection,
    range: (Bound<u64>, Bound<u64>),
) -> Result<Vec<Entry>, StoreError> {
    // SQLite holds no index beyond `i64::MAX`, so a bound past it selects the same rows.
    let limit = |index: u64| i64::try_from(index).unwrap_or(i64::MAX);
    let first = match range.0 {
        Bound::Included(index) => limit(index),
        Bound::Excluded(index) => limit(index.saturating_add(1)),
        Bound::Unbounded => 0,
    };
    let end = match range.1 {
        Bound::Included(index) => Some(limit(index.saturating_add(1))),
        Bound::Excluded(index) => Some(limit(index)),
        Bound::Unbounded => None,
    };
    connection
        .prepare(
            "SELECT log_index, term, leader, payload FROM consensus_log
             WHERE log_index >= ?1 AND (?2 IS NULL OR log_index < ?2) ORDER BY log_index",
        )
        .map_err(backend)?
        .query_map(params![first, end], |row| {
            Ok(Entry {
                log_id: log_id(row)?,
                payload: document::<Payload>(row, 3)?.into(),
            })
        })
        .map_err(backend)?
        .collect::<Result<_, _>>()
        .map_err(backend)
}

/// Add `entries` to the log.
pub(super) fn append(connection: &Connection, entries: &[Entry]) -> Result<(), StoreError> {
    let mut insert = connection
        .prepare("INSERT INTO consensus_log(log_index, term, leader, payload) VALUES (?, ?, ?, ?)")
        .map_err(backend)?;
    for entry in entries {
        let position = LogPosition::from(&entry.log_id);
        insert
            .execute(params![
                signed(position.index)?,
                signed(position.term)?,
                encode(&position.leader)?,
                encode(&Payload::from(&entry.payload))?
            ])
            .map_err(backend)?;
    }
    Ok(())
}

/// Remove every entry after `last`, or every entry when there is none to keep.
pub(super) fn truncate_after(
    connection: &Connection,
    last: Option<&LogId>,
) -> Result<(), StoreError> {
    let kept = last.map(|last| signed(last.index())).transpose()?;
    connection
        .execute(
            "DELETE FROM consensus_log WHERE ?1 IS NULL OR log_index > ?1",
            [kept],
        )
        .map_err(backend)?;
    Ok(())
}

/// Remove every entry up to `upto` from the front of the log, and remember where it now starts.
pub(super) fn purge(connection: &Connection, upto: &LogId) -> Result<(), StoreError> {
    connection
        .execute(
            "DELETE FROM consensus_log WHERE log_index <= ?",
            [signed(upto.index())?],
        )
        .map_err(backend)?;
    set_state(connection, "purged", Some(&LogPosition::from(upto)))
}
