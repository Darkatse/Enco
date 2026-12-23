//! The registrations of this node's own intent, which it counts and commits by itself.
//!
//! They are the node's tables alone: nothing here reads or writes the control plane.
use crate::sqlite::{document, optional_text, optional_unsigned, text, timestamp, unsigned};
use crate::store::control::registrations::{InitiatorColumns, initiator};
use crate::store::{BackendResult, encode, signed};
use enco_core::*;
use enco_kernel::StoreError;
use rusqlite::{Connection, Row, TransactionBehavior, params};
use std::collections::BTreeMap;

/// Record one registration of the own intent of this node, `node`, which must be the one after
/// its latest.
pub(in crate::store) fn record(
    connection: &mut Connection,
    node: NodeId,
    registration: &NodeRegistration,
) -> Result<(), StoreError> {
    let tx = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .backend()?;
    let latest: Option<u64> = tx
        .query_row("SELECT MAX(number) FROM node_registrations", [], |row| {
            optional_unsigned(row, 0)
        })
        .backend()?;
    // The rows name no node: every one of them is this node's.
    let latest = latest.map(|number| NodeRegistrationId { node, number });
    if registration.id != NodeRegistrationId::after(node, latest) {
        return Err(StoreError::backend(format!(
            "node {node} cannot record registration {} of node {} after its own {}",
            registration.id.number,
            registration.id.node,
            latest.map_or_else(|| "none".into(), |latest| latest.number.to_string())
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
    .backend()?;
    if let Some(change) = &registration.configuration {
        let configuration = change.content();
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
        .backend()?;
    }
    if let Some(change) = &registration.instructions {
        tx.execute(
            "INSERT INTO node_instructions(registration,text) VALUES (?,?)",
            params![number, change.content().map(Instructions::as_str)],
        )
        .backend()?;
    }
    tx.commit().backend()
}

/// Every registration of the own intent of this node, `node`, in order.
pub(in crate::store) fn read(
    connection: &Connection,
    node: NodeId,
) -> Result<Vec<NodeRegistration>, StoreError> {
    let mut configurations: BTreeMap<u64, FileChange<Configuration>> = query(
        connection,
        "SELECT registration,document,source FROM node_configurations",
        |row| {
            let change = match optional_text(row, 2)? {
                Some(source) => FileChange::Content(Configuration {
                    source,
                    document: document(row, 1)?,
                }),
                None => FileChange::Removed,
            };
            Ok((unsigned(row, 0)?, change))
        },
    )?;
    let mut instructions: BTreeMap<u64, FileChange<Instructions>> = query(
        connection,
        "SELECT registration,text FROM node_instructions",
        |row| {
            let change = FileChange::leaving(optional_text(row, 1)?);
            Ok((unsigned(row, 0)?, change))
        },
    )?;
    query(
        connection,
        "SELECT number,initiator,session,session_name,call,reason,followed,created_at
         FROM node_registrations ORDER BY number",
        |row| {
            let number = unsigned(row, 0)?;
            Ok(NodeRegistration {
                id: NodeRegistrationId { node, number },
                initiator: initiator(row, 1)?,
                followed: optional_unsigned(row, 6)?.map(RegistrationId),
                configuration: configurations.remove(&number),
                instructions: instructions.remove(&number),
                created_at: text(row, 7)?,
            })
        },
    )
}

fn query<T, C: FromIterator<T>>(
    connection: &Connection,
    sql: &str,
    map: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
) -> Result<C, StoreError> {
    connection
        .prepare(sql)
        .backend()?
        .query_map([], map)
        .backend()?
        .collect::<Result<_, _>>()
        .backend()
}
