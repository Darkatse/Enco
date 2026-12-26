//! Recorded command decisions in the control plane's `decisions` table.
//!
//! Each applied command writes its decision once inside the state machine's transaction; callers
//! read back their own kind of decision through typed accessors that reject mismatched variants.
use crate::sqlite::{document, text};
use crate::store::{BackendResult, encode};
use enco_core::{CommandId, RegistrationId, SessionId};
use enco_kernel::StoreError;
use enco_space::{
    ArchiveRootRejection, Archived, ChangeHolderRejection, CreateRootRejection, Decision,
    JoinRejection, Joined, RegisterRejection, RemoveMemberRejection, RemoveSecretRejection,
    SetReachabilityRejection, SetSecretRejection,
};
use rusqlite::{Connection, OptionalExtension, params};

/// Whether `command` has a recorded decision.
pub(in crate::store) fn is_decided(
    connection: &Connection,
    command: CommandId,
) -> Result<bool, StoreError> {
    connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM decisions WHERE command = ?)",
            [command.to_string()],
            |row| row.get(0),
        )
        .backend()
}

/// How `command` was decided; none when no such command was applied.
pub(in crate::store) fn decided(
    connection: &Connection,
    command: CommandId,
) -> Result<Option<Decision>, StoreError> {
    connection
        .query_row(
            "SELECT decision FROM decisions WHERE command = ?",
            [command.to_string()],
            |row| document(row, 0),
        )
        .optional()
        .backend()
}

/// Record `decision` as the outcome of `command`.
pub(in crate::store) fn write(
    connection: &Connection,
    command: CommandId,
    decision: &Decision,
) -> Result<(), StoreError> {
    connection
        .execute(
            "INSERT INTO decisions(command, decision) VALUES (?, ?)",
            params![command.to_string(), encode(decision)?],
        )
        .backend()?;
    Ok(())
}

/// Every recorded decision, in command-identity order, for snapshots.
pub(in crate::store) fn read(
    connection: &Connection,
) -> Result<Vec<(CommandId, Decision)>, StoreError> {
    connection
        .prepare("SELECT command, decision FROM decisions ORDER BY command")
        .backend()?
        .query_map([], |row| Ok((text(row, 0)?, document(row, 1)?)))
        .backend()?
        .collect::<Result<_, _>>()
        .backend()
}

/// Remove every recorded decision, before a snapshot's take their place.
pub(in crate::store) fn clear(connection: &Connection) -> Result<(), StoreError> {
    connection.execute_batch("DELETE FROM decisions;").backend()
}

/// How `command` was decided, as `own` reads a decision of its kind; none when it was not
/// applied.
///
/// Fails when `command` was decided as another kind of command under its identity, which is a
/// fault of this store.
fn decided_as<T>(
    connection: &Connection,
    command: CommandId,
    own: impl FnOnce(Decision) -> Result<T, Decision>,
) -> Result<Option<T>, StoreError> {
    decided(connection, command)?
        .map(|decision| {
            own(decision).map_err(|other| {
                StoreError::backend(format!("command {command} was decided as {other:?}"))
            })
        })
        .transpose()
}

/// How `command`, which the control plane has applied, was decided, as `own` reads a decision
/// of its kind.
///
/// Its sender reads this once the command is applied, so a command without a decision, or one
/// decided as another kind of command under its identity, is a fault of this store.
fn applied_decision<T>(
    connection: &Connection,
    command: CommandId,
    own: impl FnOnce(Decision) -> Result<T, Decision>,
) -> Result<T, StoreError> {
    decided_as(connection, command, own)?.ok_or_else(|| {
        StoreError::backend(format!("command {command} was applied without a decision"))
    })
}

/// How the `CreateRoot` command `command` was decided; fails as [`applied_decision`] says.
pub(in crate::store) fn create_root_decision(
    connection: &Connection,
    command: CommandId,
) -> Result<Result<SessionId, CreateRootRejection>, StoreError> {
    applied_decision(connection, command, |decision| match decision {
        Decision::CreateRoot(result) => Ok(result),
        other => Err(other),
    })
}

/// How the `ArchiveRoot` command `command` was decided; fails as [`applied_decision`] says.
pub(in crate::store) fn archive_root_decision(
    connection: &Connection,
    command: CommandId,
) -> Result<Result<Archived, ArchiveRootRejection>, StoreError> {
    applied_decision(connection, command, |decision| match decision {
        Decision::ArchiveRoot(result) => Ok(result),
        other => Err(other),
    })
}

/// How the `ChangeHolder` command `command` was decided; none when it was withdrawn before it was.
/// Fails as [`applied_decision`] says.
pub(in crate::store) fn change_holder_decision(
    connection: &Connection,
    command: CommandId,
) -> Result<Option<Result<(), ChangeHolderRejection>>, StoreError> {
    applied_decision(connection, command, |decision| match decision {
        Decision::ChangeHolder(result) => Ok(Some(result)),
        Decision::Withdrawn => Ok(None),
        other => Err(other),
    })
}

fn as_register(decision: Decision) -> Result<Result<RegistrationId, RegisterRejection>, Decision> {
    match decision {
        Decision::Register(result) => Ok(result),
        other => Err(other),
    }
}

/// How the `Register` command `command` was decided; fails as [`applied_decision`] says.
pub(in crate::store) fn register_decision(
    connection: &Connection,
    command: CommandId,
) -> Result<Result<RegistrationId, RegisterRejection>, StoreError> {
    applied_decision(connection, command, as_register)
}

/// How the `Register` command `command` was decided; none when it was not applied.
///
/// Fails as [`decided_as`] says for one that was.
pub(in crate::store) fn decided_registration(
    connection: &Connection,
    command: CommandId,
) -> Result<Option<Result<RegistrationId, RegisterRejection>>, StoreError> {
    decided_as(connection, command, as_register)
}

/// How the `Join` command `command` was decided; fails as [`applied_decision`] says.
pub(in crate::store) fn join_decision(
    connection: &Connection,
    command: CommandId,
) -> Result<Result<Joined, JoinRejection>, StoreError> {
    applied_decision(connection, command, |decision| match decision {
        Decision::Join(result) => Ok(result),
        other => Err(other),
    })
}

/// How the `RemoveMember` command `command` was decided; fails as [`applied_decision`] says.
pub(in crate::store) fn remove_member_decision(
    connection: &Connection,
    command: CommandId,
) -> Result<Result<(), RemoveMemberRejection>, StoreError> {
    applied_decision(connection, command, |decision| match decision {
        Decision::RemoveMember(result) => Ok(result),
        other => Err(other),
    })
}

/// How the `SetReachability` command `command` was decided; fails as [`applied_decision`] says.
pub(in crate::store) fn set_reachability_decision(
    connection: &Connection,
    command: CommandId,
) -> Result<Result<(), SetReachabilityRejection>, StoreError> {
    applied_decision(connection, command, |decision| match decision {
        Decision::SetReachability(result) => Ok(result),
        other => Err(other),
    })
}

/// How the `SetSecret` command `command` was decided; fails as [`applied_decision`] says.
pub(in crate::store) fn set_secret_decision(
    connection: &Connection,
    command: CommandId,
) -> Result<Result<u64, SetSecretRejection>, StoreError> {
    applied_decision(connection, command, |decision| match decision {
        Decision::SetSecret(result) => Ok(result),
        other => Err(other),
    })
}

/// How the `RemoveSecret` command `command` was decided; fails as [`applied_decision`] says.
pub(in crate::store) fn remove_secret_decision(
    connection: &Connection,
    command: CommandId,
) -> Result<Result<(), RemoveSecretRejection>, StoreError> {
    applied_decision(connection, command, |decision| match decision {
        Decision::RemoveSecret(result) => Ok(result),
        other => Err(other),
    })
}
