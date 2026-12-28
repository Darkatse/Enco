//! The Space's members: the record of every node that is or was one, by the node's identity.
//!
//! A record is written when a node founds the Space or joins it, or a snapshot that holds it is
//! installed. It stays once the node is removed. When the node was away is part of it, in rows of
//! its own.
use super::absences;
use crate::sqlite::{document, optional_document, optional_text, text};
use crate::store::{BackendResult, encode};
use enco_core::{Addresses, Member, MemberKind, NodeId, NodeRef, Relay, Uptime};
use enco_kernel::{Holder, StoreError};
use enco_space::{MemberRecord, MemberState, Removal};
use rusqlite::{Connection, OptionalExtension, Row, params};

/// The columns of a member's row, in the order [`record`] reads them.
const COLUMNS: &str =
    "node, name, sealing_key, uptime, identity_key, endpoint, addresses, relay, votes, removal";

/// The record of a member's row, without its absences.
fn record(row: &Row<'_>) -> rusqlite::Result<MemberRecord> {
    // The table keeps a sealing key and an uptime together, for full nodes alone.
    let kind = match optional_text(row, 2)? {
        Some(sealing_key) => MemberKind::Full {
            sealing_key,
            uptime: document(row, 3)?,
        },
        None => MemberKind::Witness,
    };
    let member = Member {
        node: text(row, 0)?,
        name: text(row, 1)?,
        kind,
        identity_key: text(row, 4)?,
        endpoint: text(row, 5)?,
        addresses: document(row, 6)?,
        relay: optional_document(row, 7)?,
    };
    // The table keeps a removed node without a vote.
    let state = match (optional_document(row, 9)?, row.get(8)?) {
        (Some(removal), _) => MemberState::Removed(removal),
        (None, true) => MemberState::Voting,
        (None, false) => MemberState::Following,
    };
    Ok(MemberRecord {
        member,
        state,
        absences: Vec::new(),
    })
}

/// The record of every node that is or was a member, in node-identity order.
pub(in crate::store) fn read(connection: &Connection) -> Result<Vec<MemberRecord>, StoreError> {
    let mut records = connection
        .prepare(&format!("SELECT {COLUMNS} FROM members ORDER BY node"))
        .backend()?
        .query_map([], record)
        .backend()?
        .collect::<Result<Vec<_>, _>>()
        .backend()?;
    let mut absences = absences::read(connection)?;
    for record in &mut records {
        record.absences = absences.remove(&record.member.node).unwrap_or_default();
    }
    Ok(records)
}

/// The Space's members now, in node-identity order.
pub(in crate::store) fn current(connection: &Connection) -> Result<Vec<Member>, StoreError> {
    let records = read(connection)?.into_iter();
    Ok(records
        .filter(|record| record.current().is_some())
        .map(|record| record.member)
        .collect())
}

/// The node `node`, which holds or held a tree, as the Space records it.
pub(in crate::store) fn holder(
    connection: &Connection,
    node: NodeId,
) -> Result<Holder, StoreError> {
    let record = connection
        .query_row(
            &format!("SELECT {COLUMNS} FROM members WHERE node = ?"),
            [node.to_string()],
            record,
        )
        .optional()
        .backend()?
        .ok_or_else(|| StoreError::backend(format!("a tree is held by an unknown node {node}")))?;
    Ok(Holder {
        removed: record.current().is_none(),
        name: record.member.name,
    })
}

/// Whether the machine of `node` is there all the time, as it declared; none when it is no full
/// node, or has no record.
pub(in crate::store) fn uptime(
    connection: &Connection,
    node: NodeId,
) -> Result<Option<Uptime>, StoreError> {
    let uptime = connection
        .query_row(
            "SELECT uptime FROM members WHERE node = ?",
            [node.to_string()],
            |row| optional_document(row, 0),
        )
        .optional()
        .backend()?;
    Ok(uptime.flatten())
}

/// The node `node`, which is or was a member, with the name the Space knows it by.
pub(in crate::store) fn node_ref(
    connection: &Connection,
    node: NodeId,
) -> Result<NodeRef, StoreError> {
    let Holder { name, .. } = holder(connection, node)?;
    Ok(NodeRef { id: node, name })
}

/// Write the record of a node that is or was a member.
pub(in crate::store) fn write(
    connection: &Connection,
    record: &MemberRecord,
) -> Result<(), StoreError> {
    let MemberRecord {
        member,
        state,
        absences,
    } = record;
    let relay = member.relay.as_ref().map(encode).transpose()?;
    let (votes, removal) = match state {
        MemberState::Voting => (true, None),
        MemberState::Following => (false, None),
        MemberState::Removed(removal) => (false, Some(encode(removal)?)),
    };
    let (sealing_key, uptime) = match &member.kind {
        MemberKind::Full {
            sealing_key,
            uptime,
        } => (Some(sealing_key.as_str()), Some(encode(uptime)?)),
        MemberKind::Witness => (None, None),
    };
    connection
        .execute(
            &format!("INSERT INTO members({COLUMNS}) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)"),
            params![
                member.node.to_string(),
                member.name.as_str(),
                sealing_key,
                uptime,
                member.identity_key.as_str(),
                member.endpoint.as_str(),
                encode(&member.addresses)?,
                relay,
                votes,
                removal,
            ],
        )
        .backend()?;
    absences::write(connection, member.node, absences)
}

/// Write that the member `node` was removed; fails when it is no member, or still votes.
pub(in crate::store) fn remove(
    connection: &Connection,
    node: NodeId,
    removal: &Removal,
) -> Result<(), StoreError> {
    let updated = connection
        .execute(
            "UPDATE members SET removal = ? WHERE node = ? AND votes = 0 AND removal IS NULL",
            params![encode(removal)?, node.to_string()],
        )
        .backend()?;
    one_updated(updated, "removal", node)
}

/// Write where the member `node` is reached; fails when it is no member.
pub(in crate::store) fn set_reachability(
    connection: &Connection,
    node: NodeId,
    addresses: &Addresses,
    relay: Option<&Relay>,
) -> Result<(), StoreError> {
    let relay = relay.map(encode).transpose()?;
    let updated = connection
        .execute(
            "UPDATE members SET addresses = ?, relay = ? WHERE node = ? AND removal IS NULL",
            params![encode(addresses)?, relay, node.to_string()],
        )
        .backend()?;
    one_updated(updated, "reachability", node)
}

/// Write the uptime of the full node `node`; fails when it is no full node.
pub(in crate::store) fn set_uptime(
    connection: &Connection,
    node: NodeId,
    uptime: Uptime,
) -> Result<(), StoreError> {
    let updated = connection
        .execute(
            "UPDATE members SET uptime = ? WHERE node = ? AND uptime IS NOT NULL AND removal IS NULL",
            params![encode(&uptime)?, node.to_string()],
        )
        .backend()?;
    one_updated(updated, "uptime", node)
}

/// Write whether the member `node` votes; fails when it is no member.
pub(in crate::store) fn set_vote(
    connection: &Connection,
    node: NodeId,
    votes: bool,
) -> Result<(), StoreError> {
    let updated = connection
        .execute(
            "UPDATE members SET votes = ? WHERE node = ? AND removal IS NULL",
            params![votes, node.to_string()],
        )
        .backend()?;
    one_updated(updated, "vote", node)
}

/// Fails unless the update of the `what` of `node` changed one row, for which it had to be in a
/// state that takes it.
pub(super) fn one_updated(updated: usize, what: &str, node: NodeId) -> Result<(), StoreError> {
    if updated == 1 {
        return Ok(());
    }
    Err(StoreError::backend(format!(
        "the {what} of node {node} matched {updated} rows"
    )))
}

/// Delete every record.
pub(in crate::store) fn clear(connection: &Connection) -> Result<(), StoreError> {
    connection.execute("DELETE FROM members", []).backend()?;
    Ok(())
}
