//! This node's record of the registrations it follows: its references, the health of the code
//! they run, and what following each registration replaced here.
//!
//! The registrations themselves are the control plane's; this module reads how it decided one,
//! and writes only the node's own tables.
use super::control::{self, registrations::Numbers};
use super::{backend, encode, signed};
use crate::sqlite::{optional_text, optional_unsigned};
use enco_core::*;
use enco_kernel::{ActivationWrite, FollowWrite, RegistrationDecision, StoreError};
use enco_space::{Decision, Rejection};
use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior, params};
pub(super) mod node;
mod read;
pub(super) use read::read;

/// What the one that offered a registration as `command` reads of its decision.
pub(super) fn offered(
    command: CommandId,
    decision: Decision,
) -> Result<RegistrationDecision, StoreError> {
    match decision {
        Decision::Registered { registration } => {
            Ok(RegistrationDecision::Accepted { registration })
        }
        Decision::Rejected {
            reason: Rejection::NotNext { .. },
        } => Ok(RegistrationDecision::NotNext),
        decision => Err(control::unexpected(command, &decision)),
    }
}

/// The latest registration this node has followed; none before the first.
fn followed(connection: &Connection) -> Result<Option<RegistrationId>, StoreError> {
    connection
        .query_row("SELECT registration FROM followed", [], |row| {
            crate::sqlite::unsigned(row, 0)
        })
        .optional()
        .map(|followed| followed.map(RegistrationId))
        .map_err(backend)
}

/// The registrations accepted after the last one this node followed, in order.
pub(super) fn unfollowed(connection: &Connection) -> Result<Vec<Registration>, StoreError> {
    control::registrations::read(connection, Numbers::After(followed(connection)?))
}

/// A reference as two columns: the registration that wrote it, and the factory code it runs.
fn reference(
    activation: Option<PluginActivation>,
) -> Result<(Option<i64>, Option<String>), StoreError> {
    Ok(match activation {
        None => (None, None),
        Some(PluginActivation::Generation {
            registration,
            factory,
        }) => (
            Some(signed(registration.0)?),
            factory.map(|artifact| artifact.to_string()),
        ),
        Some(PluginActivation::Factory {
            artifact,
            registration,
        }) => (
            registration.map(|id| signed(id.0)).transpose()?,
            Some(artifact.to_string()),
        ),
    })
}

/// The reference three columns name, absent when the first two are empty.
///
/// They are the registration that wrote it, the factory code it runs, and whether that
/// registration chose factory code run as itself, as `registration_code` records.
fn activation(row: &Row<'_>, column: usize) -> rusqlite::Result<Option<PluginActivation>> {
    let registration = optional_unsigned(row, column)?.map(RegistrationId);
    let factory: Option<ContentHash> = optional_text(row, column + 1)?;
    let itself: Option<bool> = row.get(column + 2)?;
    Ok(match (registration, factory) {
        (None, None) => None,
        (Some(registration), None) => Some(PluginActivation::Generation {
            registration,
            factory: None,
        }),
        (Some(registration), Some(artifact)) if itself == Some(false) => {
            Some(PluginActivation::Generation {
                registration,
                factory: Some(artifact),
            })
        }
        (registration, Some(artifact)) => Some(PluginActivation::Factory {
            artifact,
            registration,
        }),
    })
}

/// The code a generation ran with, as a column: the factory code's artifact, or none.
fn factory_column(code: &GenerationCode) -> Option<String> {
    code.factory.map(|artifact| artifact.to_string())
}

/// Write what following a registration changes on this node.
pub(super) fn follow(connection: &mut Connection, write: &FollowWrite) -> Result<(), StoreError> {
    let tx = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(backend)?;
    let registration = signed(write.registration.0)?;
    // A node follows the registrations in their order, each once.
    let last = followed(&tx)?;
    if write.registration.0 != last.map_or(1, |last| last.0 + 1) {
        return Err(backend(format!(
            "this node cannot follow registration {} after {}",
            write.registration,
            last.map_or_else(|| "none".into(), |last| last.to_string())
        )));
    }
    tx.execute(
        "INSERT INTO followed(singleton,registration) VALUES (1,?)
         ON CONFLICT(singleton) DO UPDATE SET registration=excluded.registration",
        [registration],
    )
    .map_err(backend)?;
    for plugin in &write.plugins {
        tx.execute(
            "INSERT INTO plugins(id) VALUES (?) ON CONFLICT(id) DO NOTHING",
            [plugin.id.to_string()],
        )
        .map_err(backend)?;
    }
    trials(&tx, &write.trials)?;
    for (plugin, previous) in &write.replaced.names {
        tx.execute(
            "INSERT INTO replaced_names(registration,plugin_id,previous) VALUES (?,?,?)",
            params![
                registration,
                plugin.to_string(),
                previous.map(|id| signed(id.0)).transpose()?
            ],
        )
        .map_err(backend)?;
    }
    if let Some(previous) = write.replaced.configuration {
        tx.execute(
            "INSERT INTO replaced_config(registration,previous) VALUES (?,?)",
            params![registration, signed(previous.0)?],
        )
        .map_err(backend)?;
    }
    references(
        &tx,
        &write.plugins,
        write.configuration.then_some(write.registration),
    )?;
    tx.commit().map_err(backend)
}

pub(super) fn activate(
    connection: &mut Connection,
    change: &ActivationWrite,
) -> Result<(), StoreError> {
    let events = super::accept::encode_events(change.event.as_slice())?;
    let tx = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(backend)?;
    trials(&tx, &change.trials)?;
    for (code, failure) in &change.failed {
        if tx
            .execute(
                "UPDATE generation_health SET status='failed',failure=?
                 WHERE registration=? AND plugin_id=? AND factory IS ?",
                params![
                    encode(failure)?,
                    signed(code.id.registration.0)?,
                    code.id.plugin.to_string(),
                    factory_column(code)
                ],
            )
            .map_err(backend)?
            != 1
        {
            return Err(StoreError::UnknownGeneration(code.id));
        }
    }
    references(&tx, &change.plugins, change.configuration)?;
    super::accept::events_in(&tx, &events)?;
    tx.commit().map_err(backend)
}

fn references(
    connection: &Connection,
    plugins: &[PluginRecord],
    config: Option<RegistrationId>,
) -> Result<(), StoreError> {
    for plugin in plugins {
        let (active_by, active_factory) = reference(plugin.active)?;
        let (rollback_by, rollback_factory) = reference(plugin.rollback_target)?;
        let changed = connection
            .execute(
                "UPDATE plugins SET named_by=?,active_by=?,active_factory=?,rollback_by=?,
                     rollback_factory=?
                 WHERE id=?",
                params![
                    plugin.named_by.map(|id| signed(id.0)).transpose()?,
                    active_by,
                    active_factory,
                    rollback_by,
                    rollback_factory,
                    plugin.id.to_string()
                ],
            )
            .map_err(backend)?;
        if changed != 1 {
            return Err(backend(format!("unknown plugin {}", plugin.id)));
        }
    }
    if let Some(id) = config {
        connection
            .execute(
                "INSERT INTO config(singleton,active) VALUES (1,?)
             ON CONFLICT(singleton) DO UPDATE SET active=excluded.active",
                [signed(id.0)?],
            )
            .map_err(backend)?;
    }
    // Durable names must stay unique after both registration and mechanical recovery.
    let conflict: Option<String> = connection
        .query_row(
            "SELECT n.name FROM plugins p
         JOIN registration_names n ON n.registration=p.named_by AND n.plugin_id=p.id
         WHERE (p.active_by IS NOT NULL OR p.active_factory IS NOT NULL) AND n.name IS NOT NULL
         GROUP BY n.name HAVING COUNT(*)>1 LIMIT 1",
            [],
            |row| row.get(0),
        )
        .optional()
        .map_err(backend)?;
    if let Some(name) = conflict {
        return Err(backend(format!("running plugin name {name} is not unique")));
    }
    Ok(())
}

/// Start a trial for each of `codes`, none of which has a standing here yet.
fn trials(connection: &Connection, codes: &[GenerationCode]) -> Result<(), StoreError> {
    for code in codes {
        connection
            .execute(
                "INSERT INTO generation_health(registration,plugin_id,factory,status)
                 VALUES (?,?,?,'trial')",
                params![
                    signed(code.id.registration.0)?,
                    code.id.plugin.to_string(),
                    factory_column(code)
                ],
            )
            .map_err(backend)?;
    }
    Ok(())
}

pub(super) fn promote(
    connection: &Connection,
    generation: GenerationCode,
) -> Result<(), StoreError> {
    if connection
        .execute(
            "UPDATE generation_health SET status='healthy'
             WHERE registration=? AND plugin_id=? AND factory IS ? AND status='trial'",
            params![
                signed(generation.id.registration.0)?,
                generation.id.plugin.to_string(),
                factory_column(&generation)
            ],
        )
        .map_err(backend)?
        != 1
    {
        return Err(backend(format!("{generation:?} is absent or not on trial")));
    }
    Ok(())
}
