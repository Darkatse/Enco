//! The control plane's own tables: the Space's version, members and secrets, the root directory
//! with its archives, the registrations, and each command's decision.
//!
//! They change only when commands are applied in log order or a snapshot is installed, inside
//! the transaction the state machine commits. Every row enters the tables through one writer.
pub(super) mod registrations;
pub(super) mod secrets;

use super::{backend, encode, rows};
use crate::sqlite::{document, optional_text, text, timestamp};
use enco_core::{CommandId, Creation, DateTime, Member, NodeId, RegistrationId, SessionId, Utc};
use enco_kernel::{RootElsewhere, StoreError};
use enco_space::{
    ArchiveRootRejection, Archived, Command, Control, ControlWrite, CreateRootRejection, Decision,
    JoinRejection, Joined, RegisterRejection, RemoveSecretRejection, Root, RootRecord,
    SPACE_VERSION, SetSecretRejection, SpaceVersion,
};
use registrations::Numbers;
use rusqlite::{Connection, OptionalExtension, Row, params};
use std::collections::BTreeSet;

/// The members of the Space this database holds, in node-identity order; none before it is
/// founded.
///
/// Fails when the Space was founded at another version than this host speaks. A store reads this
/// before its voter starts, so no voter writes over a Space of another version.
pub(super) fn founded_members(connection: &Connection) -> Result<Option<Vec<Member>>, StoreError> {
    let version: Option<u32> = connection
        .query_row("SELECT version FROM space", [], |row| row.get(0))
        .optional()
        .map_err(backend)?;
    match version.map(SpaceVersion) {
        None => Ok(None),
        Some(SPACE_VERSION) => members(connection).map(Some),
        Some(found) => Err(StoreError::SpaceVersion {
            found: found.0,
            expected: SPACE_VERSION.0,
        }),
    }
}

/// One row written to the control plane's tables: either a state change or a recorded decision.
///
/// A snapshot of the control plane is the canonical sequence of these rows that rebuilds every
/// control-plane table when replayed through [`write()`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum TableWrite {
    /// One control-plane state write, also folded into [`Control`].
    Control(Box<ControlWrite>),
    /// A command's recorded decision.
    Decision(CommandId, Decision),
}

/// The control plane as the tables hold it, which a voter reads when it starts.
///
/// Fails as [`founded_members`] does, or when the tables hold a row the fold refuses.
pub(super) fn load(connection: &mut Connection) -> Result<Control, StoreError> {
    let tx = connection.transaction().map_err(backend)?;
    Control::from_writes(state_writes(&tx)?).map_err(backend)
}

/// Decide `commands` in log order against `record` and write each decision with the rows it adds.
///
/// `record` is the control plane as the tables hold it, and folds those rows in as well.
pub(super) fn apply(
    connection: &Connection,
    record: &mut Control,
    commands: &[&Command],
) -> Result<(), StoreError> {
    let mut decided = BTreeSet::new();
    for command in commands {
        if is_decided(connection, command.id)? {
            decided.insert(command.id);
        }
    }
    let newly = record
        .apply(commands.iter().copied(), &decided)
        .map_err(backend)?;
    for (command, decision, writes) in newly {
        for row in writes {
            write(connection, &TableWrite::Control(Box::new(row)))?;
        }
        write(connection, &TableWrite::Decision(command, decision))?;
    }
    Ok(())
}

/// Whether `command` has a recorded decision.
pub(super) fn is_decided(connection: &Connection, command: CommandId) -> Result<bool, StoreError> {
    connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM decisions WHERE command = ?)",
            [command.to_string()],
            |row| row.get(0),
        )
        .map_err(backend)
}

/// How `command` was decided; none when no such command was applied.
pub(super) fn decided(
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
        .map_err(backend)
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
            own(decision)
                .map_err(|other| backend(format!("command {command} was decided as {other:?}")))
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
    decided_as(connection, command, own)?
        .ok_or_else(|| backend(format!("command {command} was applied without a decision")))
}

/// How the `CreateRoot` command `command` was decided; fails as [`applied_decision`] says.
pub(super) fn create_root_decision(
    connection: &Connection,
    command: CommandId,
) -> Result<Result<SessionId, CreateRootRejection>, StoreError> {
    applied_decision(connection, command, |decision| match decision {
        Decision::CreateRoot(result) => Ok(result),
        other => Err(other),
    })
}

/// How the `ArchiveRoot` command `command` was decided; fails as [`applied_decision`] says.
pub(super) fn archive_root_decision(
    connection: &Connection,
    command: CommandId,
) -> Result<Result<Archived, ArchiveRootRejection>, StoreError> {
    applied_decision(connection, command, |decision| match decision {
        Decision::ArchiveRoot(result) => Ok(result),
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
pub(super) fn register_decision(
    connection: &Connection,
    command: CommandId,
) -> Result<Result<RegistrationId, RegisterRejection>, StoreError> {
    applied_decision(connection, command, as_register)
}

/// How the `Register` command `command` was decided; none when it was not applied.
///
/// Fails as [`decided_as`] says for one that was.
pub(super) fn decided_registration(
    connection: &Connection,
    command: CommandId,
) -> Result<Option<Result<RegistrationId, RegisterRejection>>, StoreError> {
    decided_as(connection, command, as_register)
}

/// How the `Join` command `command` was decided; fails as [`applied_decision`] says.
pub(super) fn join_decision(
    connection: &Connection,
    command: CommandId,
) -> Result<Result<Joined, JoinRejection>, StoreError> {
    applied_decision(connection, command, |decision| match decision {
        Decision::Join(result) => Ok(result),
        other => Err(other),
    })
}

/// How the `SetSecret` command `command` was decided; fails as [`applied_decision`] says.
pub(super) fn set_secret_decision(
    connection: &Connection,
    command: CommandId,
) -> Result<Result<u64, SetSecretRejection>, StoreError> {
    applied_decision(connection, command, |decision| match decision {
        Decision::SetSecret(result) => Ok(result),
        other => Err(other),
    })
}

/// How the `RemoveSecret` command `command` was decided; fails as [`applied_decision`] says.
pub(super) fn remove_secret_decision(
    connection: &Connection,
    command: CommandId,
) -> Result<Result<(), RemoveSecretRejection>, StoreError> {
    applied_decision(connection, command, |decision| match decision {
        Decision::RemoveSecret(result) => Ok(result),
        other => Err(other),
    })
}

/// Whether the control plane has archived the listed root `root`.
pub(super) fn is_archived(connection: &Connection, root: SessionId) -> Result<bool, StoreError> {
    connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM root_archives WHERE root = ?)",
            [root.to_string()],
            |row| row.get(0),
        )
        .map_err(backend)
}

/// The Space's members, in node-identity order.
pub(super) fn members(connection: &Connection) -> Result<Vec<Member>, StoreError> {
    connection
        .prepare(&format!(
            "SELECT {MEMBER_COLUMNS} FROM members ORDER BY node"
        ))
        .map_err(backend)?
        .query_map([], member_row)
        .map_err(backend)?
        .collect::<Result<_, _>>()
        .map_err(backend)
}

/// The columns of a member's row, in the order [`member_row`] reads them.
const MEMBER_COLUMNS: &str = "node, name, sealing_key, identity_key, endpoint, addresses";

fn member_row(row: &Row<'_>) -> rusqlite::Result<Member> {
    Ok(Member {
        node: text(row, 0)?,
        name: text(row, 1)?,
        sealing_key: text(row, 2)?,
        identity_key: text(row, 3)?,
        endpoint: text(row, 4)?,
        addresses: document(row, 5)?,
    })
}

/// The unarchived roots created to run on another node than `node`, each with the name of the
/// member that holds it, in name order.
pub(super) fn roots_elsewhere(
    connection: &Connection,
    node: NodeId,
) -> Result<Vec<RootElsewhere>, StoreError> {
    connection
        .prepare(
            "SELECT r.id, r.name, r.created_at, m.name
             FROM root_directory r JOIN members m ON m.node = r.node
             WHERE r.node != ? AND r.id NOT IN (SELECT root FROM root_archives)
             ORDER BY r.name",
        )
        .map_err(backend)?
        .query_map([node.to_string()], |row| {
            Ok(RootElsewhere {
                id: text(row, 0)?,
                name: text(row, 1)?,
                created_at: text(row, 2)?,
                holder: text(row, 3)?,
            })
        })
        .map_err(backend)?
        .collect::<Result<_, _>>()
        .map_err(backend)
}

/// The root directory, in identity order, each root with its archive.
fn roots(connection: &Connection) -> Result<Vec<RootRecord>, StoreError> {
    connection
        .prepare(
            "SELECT r.id,r.name,r.created_at,r.node,r.profile,r.working_dir_node,r.working_dir_path,a.at
             FROM root_directory r LEFT JOIN root_archives a ON a.root = r.id ORDER BY r.id",
        )
        .map_err(backend)?
        .query_map([], root_record)
        .map_err(backend)?
        .collect::<Result<_, _>>()
        .map_err(backend)
}

fn root_record(row: &Row<'_>) -> rusqlite::Result<RootRecord> {
    let creation = Creation {
        id: text(row, 0)?,
        name: text(row, 1)?,
        parent: None,
        created_at: text(row, 2)?,
        node: text(row, 3)?,
        profile: text(row, 4)?,
        working_dir: rows::working_dir(row, 5, 6)?,
    };
    let root = Root::try_from(creation).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(error))
    })?;
    Ok(RootRecord {
        root,
        archived_at: optional_text(row, 7)?,
    })
}

/// The single writer that turns a [`TableWrite`] into control-plane SQL rows.
fn write(connection: &Connection, row: &TableWrite) -> Result<(), StoreError> {
    match row {
        TableWrite::Control(control_write) => match control_write.as_ref() {
            ControlWrite::Version(version) => found(connection, *version),
            ControlWrite::Member(member) => add_member(connection, member),
            ControlWrite::Root(root) => list_root(connection, root),
            ControlWrite::ArchiveRoot { root, at } => archive_root(connection, *root, *at),
            ControlWrite::Registration(registration) => {
                registrations::write(connection, registration)
            }
            ControlWrite::Secret(secret) => secrets::write(connection, secret),
            ControlWrite::ResealSecret { name, sealed } => {
                secrets::reseal(connection, name, sealed)
            }
        },
        TableWrite::Decision(command, decision) => record_decision(connection, *command, decision),
    }
}

fn record_decision(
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

fn found(connection: &Connection, version: SpaceVersion) -> Result<(), StoreError> {
    connection
        .execute(
            "INSERT INTO space(singleton, version) VALUES (1, ?)",
            [version.0],
        )
        .map_err(backend)?;
    Ok(())
}

fn add_member(connection: &Connection, member: &Member) -> Result<(), StoreError> {
    connection
        .execute(
            &format!("INSERT INTO members({MEMBER_COLUMNS}) VALUES (?, ?, ?, ?, ?, ?)"),
            params![
                member.node.to_string(),
                member.name.as_str(),
                member.sealing_key.as_str(),
                member.identity_key.as_str(),
                member.endpoint.as_str(),
                encode(&member.addresses)?,
            ],
        )
        .map_err(backend)?;
    Ok(())
}

fn list_root(connection: &Connection, root: &Root) -> Result<(), StoreError> {
    let creation = root.creation();
    connection
        .execute(
            "INSERT INTO root_directory(id,name,created_at,node,profile,working_dir_node,working_dir_path)
             VALUES (?,?,?,?,?,?,?)",
            params![
                creation.id.to_string(),
                creation.name.as_str(),
                timestamp(creation.created_at),
                creation.node.to_string(),
                creation.profile.as_str(),
                creation.working_dir.node.to_string(),
                creation.working_dir.path_str(),
            ],
        )
        .map_err(backend)?;
    Ok(())
}

fn archive_root(
    connection: &Connection,
    root: SessionId,
    at: DateTime<Utc>,
) -> Result<(), StoreError> {
    connection
        .execute(
            "INSERT INTO root_archives(root, at) VALUES (?, ?)",
            params![root.to_string(), timestamp(at)],
        )
        .map_err(backend)?;
    Ok(())
}

/// The rows of the control plane the tables hold, laid out as [`Control::founded_writes`] does;
/// none before the Space is founded.
fn state_writes(connection: &Connection) -> Result<Vec<ControlWrite>, StoreError> {
    let Some(members) = founded_members(connection)? else {
        return Ok(Vec::new());
    };
    Ok(Control::founded_writes(
        SPACE_VERSION,
        members,
        roots(connection)?,
        registrations::read(connection, Numbers::All)?,
        secrets::read(connection)?,
    ))
}

/// Everything recorded so far, as the canonical sequence of rows that rebuilds the tables.
pub(super) fn snapshot(connection: &Connection) -> Result<Vec<TableWrite>, StoreError> {
    let mut rows: Vec<_> = state_writes(connection)?
        .into_iter()
        .map(|write| TableWrite::Control(Box::new(write)))
        .collect();
    let decisions: Vec<_> = connection
        .prepare("SELECT command, decision FROM decisions ORDER BY command")
        .map_err(backend)?
        .query_map([], |row| {
            Ok(TableWrite::Decision(text(row, 0)?, document(row, 1)?))
        })
        .map_err(backend)?
        .collect::<Result<_, _>>()
        .map_err(backend)?;
    rows.extend(decisions);
    Ok(rows)
}

/// Replace everything recorded with `rows`; returns the control plane folded from those rows.
///
/// What this node runs refers to registrations, so the references are checked when the
/// transaction commits: a snapshot that lacks one a reference names fails to install.
pub(super) fn install(connection: &Connection, rows: &[TableWrite]) -> Result<Control, StoreError> {
    let record = Control::from_writes(rows.iter().filter_map(|row| match row {
        TableWrite::Control(write) => Some(write.as_ref().clone()),
        TableWrite::Decision(..) => None,
    }))
    .map_err(backend)?;
    connection
        .execute_batch(
            "PRAGMA defer_foreign_keys = ON;
             DELETE FROM decisions; DELETE FROM root_archives; DELETE FROM root_directory;
             DELETE FROM members; DELETE FROM space;",
        )
        .map_err(backend)?;
    registrations::clear(connection)?;
    secrets::clear(connection)?;
    for row in rows {
        write(connection, row)?;
    }
    Ok(record)
}
