//! The registrations of this node's own intent, which it counts and commits by itself.
//!
//! They are the node's tables alone: nothing here reads or writes the control plane.
use crate::sqlite::{document, optional_text, optional_unsigned, text, timestamp, unsigned};
use crate::store::control::registrations::{InitiatorColumns, initiator};
use crate::store::{backend, encode, signed};
use enco_core::*;
use enco_kernel::{NodeIntent, StoreError};
use rusqlite::{Connection, Row, TransactionBehavior, params};
use std::collections::BTreeMap;

/// Record one registration of the own intent of this node, `node`, which must be the one after
/// its latest.
pub(in crate::store) fn record(
    connection: &mut Connection,
    node: NodeId,
    registration: &NodeRegistration,
) -> Result<(), StoreError> {
    // The rows name no node: every one of them is this node's.
    if registration.id.node != node {
        return Err(backend(format!(
            "node {node} cannot record a registration of node {}",
            registration.id.node
        )));
    }
    let tx = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(backend)?;
    let latest: Option<u64> = tx
        .query_row("SELECT MAX(number) FROM node_registrations", [], |row| {
            optional_unsigned(row, 0)
        })
        .map_err(backend)?;
    if registration.id.number != latest.map_or(1, |latest| latest + 1) {
        return Err(backend(format!(
            "this node cannot record its own registration {} after {}",
            registration.id.number,
            latest.map_or_else(|| "none".into(), |latest| latest.to_string())
        )));
    }
    let number = signed(registration.id.number)?;
    let initiator = InitiatorColumns::of(&registration.initiator);
    tx.execute(
        "INSERT INTO node_registrations(number,initiator,session,session_name,call,reason,
             followed,created_at)
         VALUES (?,?,?,?,?,?,?,?)",
        params![
            number,
            initiator.initiator,
            initiator.session,
            initiator.session_name,
            initiator.call,
            initiator.reason,
            registration
                .followed
                .map(|followed| signed(followed.0))
                .transpose()?,
            timestamp(registration.created_at)
        ],
    )
    .map_err(backend)?;
    if let Some(configuration) = registration.configuration.left() {
        tx.execute(
            "INSERT INTO node_configurations(registration,document,source) VALUES (?,?,?)",
            params![
                number,
                configuration
                    .map(|configuration| encode(&configuration.document))
                    .transpose()?,
                configuration.map(|configuration| configuration.source.to_string())
            ],
        )
        .map_err(backend)?;
    }
    if let Some(instructions) = registration.instructions.left() {
        tx.execute(
            "INSERT INTO node_instructions(registration,text) VALUES (?,?)",
            params![number, instructions.map(Instructions::as_str)],
        )
        .map_err(backend)?;
    }
    tx.commit().map_err(backend)
}

/// Every registration of the own intent of this node, `node`.
pub(in crate::store) fn read(
    connection: &Connection,
    node: NodeId,
) -> Result<NodeIntent, StoreError> {
    let mut configurations: BTreeMap<u64, NodeChange<NodeConfiguration>> = query(
        connection,
        "SELECT registration,document,source FROM node_configurations",
        |row| {
            let change = match optional_text(row, 2)? {
                Some(source) => NodeChange::Content(NodeConfiguration {
                    source,
                    document: document(row, 1)?,
                }),
                None => NodeChange::Removed,
            };
            Ok((unsigned(row, 0)?, change))
        },
    )?;
    let mut instructions: BTreeMap<u64, NodeChange<Instructions>> = query(
        connection,
        "SELECT registration,text FROM node_instructions",
        |row| {
            let change = optional_text(row, 1)?.map_or(NodeChange::Removed, NodeChange::Content);
            Ok((unsigned(row, 0)?, change))
        },
    )?;
    let registrations = query(
        connection,
        "SELECT number,initiator,session,session_name,call,reason,followed,created_at
         FROM node_registrations",
        |row| {
            let number = unsigned(row, 0)?;
            let id = NodeRegistrationId { node, number };
            Ok((
                id,
                NodeRegistration {
                    id,
                    initiator: initiator(row, 1)?,
                    followed: optional_unsigned(row, 6)?.map(RegistrationId),
                    configuration: configurations.remove(&number).unwrap_or_default(),
                    instructions: instructions.remove(&number).unwrap_or_default(),
                    created_at: text(row, 7)?,
                },
            ))
        },
    )?;
    Ok(NodeIntent { registrations })
}

fn query<T, C: FromIterator<T>>(
    connection: &Connection,
    sql: &str,
    map: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
) -> Result<C, StoreError> {
    connection
        .prepare(sql)
        .map_err(backend)?
        .query_map([], map)
        .map_err(backend)?
        .collect::<Result<_, _>>()
        .map_err(backend)
}
