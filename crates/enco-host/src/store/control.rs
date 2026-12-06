//! The control plane's own tables: the Space's version and how each command was decided.
//!
//! They change only when commands are applied in log order or a snapshot is installed, inside
//! the transaction the state machine commits.
use super::{backend, encode};
use crate::sqlite::{document, text};
use enco_core::CommandId;
use enco_kernel::StoreError;
use enco_space::{Command, Control, ControlWrite, Decision, SPACE_VERSION, SpaceVersion};
use rusqlite::{Connection, OptionalExtension, params};

/// Everything the control plane has recorded, in one fixed order: what a node installs in place
/// of the log that led to it.
///
/// It names no version: a host speaks one, and installs only what a host of the same version
/// built.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Snapshot {
    founded: bool,
    decisions: Vec<(CommandId, Decision)>,
}

/// Whether the Space is founded.
///
/// Fails when it was founded at another version than this host speaks: every reader of the
/// control plane learns that here, before it reads anything else.
pub(super) fn founded(connection: &Connection) -> Result<bool, StoreError> {
    let version = connection
        .query_row("SELECT version FROM space", [], |row| row.get(0))
        .optional()
        .map_err(backend)?;
    match version.map(SpaceVersion) {
        None => Ok(false),
        Some(SPACE_VERSION) => Ok(true),
        Some(found) => Err(StoreError::SpaceVersion {
            found: found.0,
            expected: SPACE_VERSION.0,
        }),
    }
}

/// Decide `commands` in log order, and write each decision with the rows it adds.
pub(super) fn apply(connection: &Connection, commands: &[&Command]) -> Result<(), StoreError> {
    // Entries that carry no command leave the control plane as it is.
    if commands.is_empty() {
        return Ok(());
    }
    let mut control = load(connection, commands)?;
    for command in commands {
        if let Some(decided) = control.apply(command) {
            decide(connection, command.id, &decided.decision)?;
            for write in &decided.writes {
                record(connection, write)?;
            }
        }
    }
    Ok(())
}

/// The facts the decisions of `commands` read.
fn load(connection: &Connection, commands: &[&Command]) -> Result<Control, StoreError> {
    let mut decided = Vec::new();
    let mut recorded = connection
        .prepare("SELECT EXISTS(SELECT 1 FROM decisions WHERE command = ?)")
        .map_err(backend)?;
    for command in commands {
        if recorded
            .query_row([command.id.to_string()], |row| row.get(0))
            .map_err(backend)?
        {
            decided.push(command.id);
        }
    }
    Ok(if founded(connection)? {
        // The control plane records no root and no registration yet.
        Control::founded([], None, decided)
    } else {
        Control::unfounded(decided)
    })
}

fn decide(
    connection: &Connection,
    command: CommandId,
    decision: &Decision,
) -> Result<(), StoreError> {
    connection
        .execute(
            "INSERT INTO decisions(command, decision) VALUES (?, ?)",
            params![command.to_string(), encode(decision)?],
        )
        .map_err(backend)?;
    Ok(())
}

fn record(connection: &Connection, write: &ControlWrite) -> Result<(), StoreError> {
    match write {
        ControlWrite::Version(version) => {
            connection
                .execute(
                    "INSERT INTO space(singleton, version) VALUES (1, ?)",
                    [version.0],
                )
                .map_err(backend)?;
            Ok(())
        }
        // No command this store submits adds these rows; each arrives with the path that does.
        ControlWrite::Root(_) | ControlWrite::Archive { .. } | ControlWrite::Registration(_) => {
            Err(backend("the control plane does not record this row yet"))
        }
    }
}

/// Everything recorded so far.
pub(super) fn snapshot(connection: &Connection) -> Result<Snapshot, StoreError> {
    let decisions = connection
        .prepare("SELECT command, decision FROM decisions ORDER BY command")
        .map_err(backend)?
        .query_map([], |row| Ok((text(row, 0)?, document(row, 1)?)))
        .map_err(backend)?
        .collect::<Result<_, _>>()
        .map_err(backend)?;
    Ok(Snapshot {
        founded: founded(connection)?,
        decisions,
    })
}

/// Replace everything recorded with `snapshot`.
pub(super) fn install(connection: &Connection, snapshot: &Snapshot) -> Result<(), StoreError> {
    connection
        .execute_batch("DELETE FROM decisions; DELETE FROM space;")
        .map_err(backend)?;
    if snapshot.founded {
        record(connection, &ControlWrite::Version(SPACE_VERSION))?;
    }
    for (command, decision) in &snapshot.decisions {
        decide(connection, *command, decision)?;
    }
    Ok(())
}
