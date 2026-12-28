//! This node's record of the registrations it follows: its references, the health of the code
//! they run, and what each follow replaced here.
//!
//! The registrations themselves are the control plane's; this module reads how it decided one,
//! and writes only the node's own tables.
use super::control::{self, registrations::Numbers};
use super::{BackendResult, Database, encode, signed};
use crate::sqlite::{optional_text, optional_unsigned, text, unknown, unsigned};
use enco_core::*;
use enco_kernel::{ActivationWrite, FollowWrite, ReferenceWrite, RegistrationDecision, StoreError};
use enco_space::RegisterRejection;
use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior, params};
pub(super) mod node;
mod read;
pub(super) use read::read;

/// What came of the registration that `command`, which was decided, offered.
pub(super) fn offered(
    connection: &Connection,
    command: CommandId,
) -> Result<RegistrationDecision, StoreError> {
    Ok(match control::register_decision(connection, command)? {
        Ok(registration) => RegistrationDecision::Accepted { registration },
        Err(RegisterRejection::NotNext { .. }) => RegistrationDecision::NotNext,
    })
}

/// The latest registration this node has followed through; none before its first follow.
pub(super) fn followed(connection: &Connection) -> Result<Option<RegistrationId>, StoreError> {
    connection
        .query_row("SELECT MAX(registration) FROM followed", [], |row| {
            optional_unsigned(row, 0)
        })
        .map(|followed| followed.map(RegistrationId))
        .backend()
}

/// The registrations accepted after the last one this node followed through, in order.
pub(super) fn unfollowed(connection: &Connection) -> Result<Vec<Registration>, StoreError> {
    control::registrations::read(connection, Numbers::After(followed(connection)?))
}

/// A reference as three columns: its kind, the registration that wrote it, and the factory code
/// it runs; none of them when there is no reference.
type ReferenceColumns = (Option<&'static str>, Option<i64>, Option<String>);

fn reference(activation: Option<PluginActivation>) -> Result<ReferenceColumns, StoreError> {
    let Some(activation) = activation else {
        return Ok((None, None, None));
    };
    let by = activation
        .registration()
        .map(|id| signed(id.0))
        .transpose()?;
    Ok(match activation {
        PluginActivation::Generation { factory, .. } => (
            Some("generation"),
            by,
            factory.map(|factory| factory.to_string()),
        ),
        PluginActivation::Factory { artifact, .. } => {
            (Some("factory"), by, Some(artifact.to_string()))
        }
    })
}

/// The reference that the three columns from `first` on hold, as [`reference()`] writes them.
fn activation(row: &Row<'_>, first: usize) -> rusqlite::Result<Option<PluginActivation>> {
    let (by, factory) = (first + 1, first + 2);
    Ok(match row.get::<_, Option<String>>(first)?.as_deref() {
        None => None,
        Some("generation") => Some(PluginActivation::Generation {
            registration: RegistrationId(unsigned(row, by)?),
            factory: optional_text(row, factory)?,
        }),
        Some("factory") => Some(PluginActivation::Factory {
            artifact: text(row, factory)?,
            registration: optional_unsigned(row, by)?.map(RegistrationId),
        }),
        Some(kind) => return Err(unknown(first, "reference", kind)),
    })
}

/// The code a generation ran with, as a column: the factory code's artifact, or none.
fn factory_column(code: &GenerationCode) -> Option<String> {
    code.factory.map(|artifact| artifact.to_string())
}

/// Write what one follow changes on this node.
pub(super) fn follow(connection: &mut Connection, write: &FollowWrite) -> Result<(), StoreError> {
    let tx = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .backend()?;
    let registration = signed(write.through.0)?;
    // A node follows forward only, and only through a registration the control plane holds.
    let last = followed(&tx)?;
    if last.is_some_and(|last| write.through <= last)
        || control::registrations::latest(&tx)?.is_none_or(|latest| write.through > latest)
    {
        return Err(StoreError::backend(format!(
            "this node cannot follow through registration {} after {}",
            write.through,
            last.map_or_else(|| "none".into(), |last| last.to_string())
        )));
    }
    tx.execute(
        "INSERT INTO followed(registration) VALUES (?)",
        [registration],
    )
    .backend()?;
    for (plugin, previous) in &write.replaced.names {
        tx.execute(
            "INSERT INTO replaced_names(registration,plugin_id,previous) VALUES (?,?,?)",
            params![
                registration,
                plugin.to_string(),
                previous.map(|id| signed(id.0)).transpose()?
            ],
        )
        .backend()?;
    }
    if let Some(previous) = write.replaced.configuration {
        tx.execute(
            "INSERT INTO replaced_config(registration,previous) VALUES (?,?)",
            params![registration, signed(previous.0)?],
        )
        .backend()?;
    }
    references(&tx, &write.references)?;
    tx.commit().backend()
}

pub(super) fn activate(
    database: &mut Database,
    change: &ActivationWrite,
) -> Result<(), StoreError> {
    let events = super::accept::encode_events(change.event.as_slice())?;
    let mut tx = database.session_transaction()?;
    references(&tx, &change.references)?;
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
            .backend()?
            != 1
        {
            return Err(StoreError::UnknownGeneration(code.id));
        }
    }
    super::accept::events_in(&mut tx, &events, None)?;
    tx.commit()
}

/// Write the references this node moves, and start the trials they bring.
fn references(connection: &Connection, write: &ReferenceWrite) -> Result<(), StoreError> {
    trials(connection, &write.trials)?;
    for plugin in &write.plugins {
        let (active_kind, active_by, active_factory) = reference(plugin.active)?;
        let (rollback_kind, rollback_by, rollback_factory) = reference(plugin.rollback_target)?;
        connection
            .execute(
                "INSERT INTO plugins(id,named_by,active_kind,active_by,active_factory,
                     rollback_kind,rollback_by,rollback_factory)
                 VALUES (?,?,?,?,?,?,?,?)
                 ON CONFLICT(id) DO UPDATE SET named_by=excluded.named_by,
                     active_kind=excluded.active_kind,active_by=excluded.active_by,
                     active_factory=excluded.active_factory,
                     rollback_kind=excluded.rollback_kind,rollback_by=excluded.rollback_by,
                     rollback_factory=excluded.rollback_factory",
                params![
                    plugin.id.to_string(),
                    plugin.named_by.map(|id| signed(id.0)).transpose()?,
                    active_kind,
                    active_by,
                    active_factory,
                    rollback_kind,
                    rollback_by,
                    rollback_factory
                ],
            )
            .backend()?;
    }
    if let Some(id) = write.configuration {
        connection
            .execute(
                "INSERT INTO config(singleton,active) VALUES (1,?)
             ON CONFLICT(singleton) DO UPDATE SET active=excluded.active",
                [signed(id.0)?],
            )
            .backend()?;
    }
    // Durable names must stay unique after both registration and mechanical recovery.
    let conflict: Option<String> = connection
        .query_row(
            "SELECT n.name FROM plugins p
         JOIN registration_plugins n ON n.registration=p.named_by AND n.plugin_id=p.id
         WHERE p.active_kind IS NOT NULL AND n.name IS NOT NULL
         GROUP BY n.name HAVING COUNT(*)>1 LIMIT 1",
            [],
            |row| row.get(0),
        )
        .optional()
        .backend()?;
    if let Some(name) = conflict {
        return Err(StoreError::backend(format!(
            "running plugin name {name} is not unique"
        )));
    }
    Ok(())
}

/// Start a trial for each of `codes`, none of which was tried here before.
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
            .backend()?;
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
        .backend()?
        != 1
    {
        return Err(StoreError::backend(format!(
            "{generation:?} is absent or not on trial"
        )));
    }
    Ok(())
}
