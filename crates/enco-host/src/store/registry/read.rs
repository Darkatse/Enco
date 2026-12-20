//! Reconstruct the registry's durable facts: the accepted registrations, and this node's own
//! references and observations.
use super::{BackendResult, activation};
use crate::sqlite::optional_unsigned;
use crate::store::control::registrations::{self, Numbers};
use crate::store::rows;
use enco_core::*;
use enco_kernel::{NodeState, RegistryState, Replaced, StoreError};
use rusqlite::{Connection, OptionalExtension, Row};
use std::collections::BTreeMap;

pub(in crate::store) fn read(
    connection: &Connection,
    this_node: NodeId,
) -> Result<RegistryState, StoreError> {
    let intent = registrations::read(connection, Numbers::All)?
        .into_iter()
        .collect();
    Ok(RegistryState {
        node: node(connection)?,
        node_intent: super::node::read(connection, this_node)?,
        intent,
    })
}

/// This node's references, health, configuration and what each of its follows replaced here.
fn node(connection: &Connection) -> Result<NodeState, StoreError> {
    let mut replaced: BTreeMap<RegistrationId, Replaced> =
        query(connection, "SELECT registration FROM followed", |row| {
            Ok((RegistrationId(rows::unsigned(row, 0)?), Replaced::default()))
        })?;
    let names = query::<_, Vec<_>>(
        connection,
        "SELECT registration, plugin_id, previous FROM replaced_names",
        |row| {
            Ok((
                RegistrationId(rows::unsigned(row, 0)?),
                rows::text(row, 1)?,
                optional_unsigned(row, 2)?.map(RegistrationId),
            ))
        },
    )?;
    for (registration, plugin, previous) in names {
        replaced
            .get_mut(&registration)
            .ok_or_else(|| {
                StoreError::backend(format!(
                    "no follow went through registration {registration}"
                ))
            })?
            .names
            .insert(plugin, previous);
    }
    let configs = query::<_, Vec<_>>(
        connection,
        "SELECT registration, previous FROM replaced_config",
        |row| {
            Ok((
                RegistrationId(rows::unsigned(row, 0)?),
                RegistrationId(rows::unsigned(row, 1)?),
            ))
        },
    )?;
    for (registration, previous) in configs {
        replaced
            .get_mut(&registration)
            .ok_or_else(|| {
                StoreError::backend(format!(
                    "no follow went through registration {registration}"
                ))
            })?
            .configuration = Some(previous);
    }
    Ok(NodeState {
        plugins: query(
            connection,
            "SELECT p.id, p.named_by, p.active_by, p.active_factory, a.factory,
                    p.rollback_by, p.rollback_factory, r.factory
             FROM plugins p
             LEFT JOIN registration_code a ON a.registration=p.active_by AND a.plugin_id=p.id
             LEFT JOIN registration_code r ON r.registration=p.rollback_by AND r.plugin_id=p.id",
            |row| {
                let id = rows::text(row, 0)?;
                Ok((
                    id,
                    PluginRecord {
                        id,
                        named_by: optional_unsigned(row, 1)?.map(RegistrationId),
                        active: activation(row, 2)?,
                        rollback_target: activation(row, 5)?,
                    },
                ))
            },
        )?,
        health: query(
            connection,
            "SELECT registration, plugin_id, factory, status, COALESCE(failure, 'null')
             FROM generation_health",
            |row| {
                let code = GenerationCode {
                    id: GenerationId {
                        registration: RegistrationId(rows::unsigned(row, 0)?),
                        plugin: rows::text(row, 1)?,
                    },
                    factory: crate::sqlite::optional_text(row, 2)?,
                };
                let health = match row.get::<_, String>(3)?.as_str() {
                    "trial" => Health::Trial,
                    "healthy" => Health::Healthy,
                    "failed" => Health::Failed {
                        failure: rows::document(row, 4)?,
                    },
                    kind => return Err(invalid_kind(3, kind)),
                };
                Ok((code, health))
            },
        )?,
        configuration: connection
            .query_row("SELECT active FROM config WHERE singleton=1", [], |row| {
                Ok(RegistrationId(rows::unsigned(row, 0)?))
            })
            .optional()
            .backend()?,
        replaced,
    })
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

fn invalid_kind(column: usize, kind: &str) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(
        column,
        rusqlite::types::Type::Text,
        format!("unknown health status {kind}").into(),
    )
}
