//! The control plane's own tables, which hold what every node of the Space agrees on.
//!
//! That is the Space's version, its members, secrets, memories and roots, who holds the channel
//! accounts, the registrations, and each command's decision.
//!
//! A root has its entry in the directory, the changes of its tree's holder, and its archive.
//!
//! They change only when commands are applied in log order or a snapshot is installed, inside
//! the transaction the state machine commits. Every row enters the tables through one writer.
pub(super) mod absences;
pub(super) mod accounts;
pub(super) mod decisions;
pub(super) mod members;
pub(super) mod memories;
pub(super) mod registrations;
pub(super) mod secrets;

pub(super) use decisions::{
    archive_root_decision, change_holder_decision, create_root_decision, decided,
    forget_memory_decision, is_decided, join_decision, register_decision, release_account_decision,
    remove_member_decision, remove_secret_decision, save_memory_decision, set_secret_decision,
    set_voters_decision, take_account_decision, update_member_decision, update_memory_decision,
};

use super::{BackendResult, FoundedError, encode, rows, signed};
use crate::sqlite::{document, optional_text, text, timestamp};
use enco_core::{Binding, CommandId, Creation, DateTime, SessionId, SessionName, Utc};
use enco_kernel::StoreError;
use enco_space::{
    Command, Control, ControlWrite, Decision, HolderChange, MemberRecord, Root, RootRecord,
    SPACE_VERSION, SpaceVersion,
};
use registrations::Numbers;
use rusqlite::{Connection, OptionalExtension, Row, params};
use std::collections::BTreeSet;

/// The record of every node that is or was a member of the Space this database holds, in
/// node-identity order; none before it is founded.
///
/// Fails when the Space was founded at another version than this host speaks. A store reads this
/// before its replica starts, so no replica writes over a Space of another version.
pub(super) fn founded_records(
    connection: &Connection,
) -> Result<Option<Vec<MemberRecord>>, FoundedError> {
    let version: Option<u32> = connection
        .query_row("SELECT version FROM space", [], |row| row.get(0))
        .optional()
        .backend()?;
    match version.map(SpaceVersion) {
        None => Ok(None),
        Some(SPACE_VERSION) => Ok(Some(members::read(connection)?)),
        Some(found) => Err(FoundedError::SpaceVersion {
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

/// The control plane as the tables hold it, which a replica reads when it starts.
///
/// Fails as [`founded_records`] does, or when the tables hold a row the fold refuses.
pub(super) fn load(connection: &mut Connection) -> Result<Control, StoreError> {
    let tx = connection.transaction().backend()?;
    Control::from_writes(state_writes(&tx)?).backend()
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
    let newly = record.apply(commands.iter().copied(), &decided).backend()?;
    for (command, decision, writes) in newly {
        for row in writes {
            write(connection, &TableWrite::Control(Box::new(row)))?;
        }
        write(connection, &TableWrite::Decision(command, decision))?;
    }
    Ok(())
}

/// The root directory's rows, each a root with its archive, as [`root_record`] reads them.
const ROOTS: &str =
    "SELECT r.id,r.name,r.created_at,r.node,r.profile,r.working_dir_node,r.working_dir_path,a.at
     FROM root_directory r LEFT JOIN root_archives a ON a.root = r.id";

/// The root directory, in identity order.
fn roots(connection: &Connection) -> Result<Vec<RootRecord>, StoreError> {
    let mut roots = connection
        .prepare(&format!("{ROOTS} ORDER BY r.id"))
        .backend()?
        .query_map([], root_record)
        .backend()?
        .collect::<Result<Vec<_>, _>>()
        .backend()?;
    for root in &mut roots {
        root.holder_changes = holder_changes(connection, root.root.id())?;
    }
    Ok(roots)
}

/// The root whose identity is `id`, on whichever node it runs; none when `id` is no root's.
pub(super) fn root(
    connection: &Connection,
    id: SessionId,
) -> Result<Option<RootRecord>, StoreError> {
    let root = connection
        .query_row(
            &format!("{ROOTS} WHERE r.id = ?"),
            [id.to_string()],
            root_record,
        )
        .optional()
        .backend()?;
    let Some(mut root) = root else {
        return Ok(None);
    };
    root.holder_changes = holder_changes(connection, id)?;
    Ok(Some(root))
}

/// Every change of the holder of the tree of `root`, in order.
fn holder_changes(
    connection: &Connection,
    root: SessionId,
) -> Result<Vec<HolderChange>, StoreError> {
    connection
        .prepare("SELECT node,epoch,cause FROM holder_changes WHERE root = ? ORDER BY epoch")
        .backend()?
        .query_map([root.to_string()], |row| {
            Ok(HolderChange {
                binding: rows::binding(row, 0, 1)?,
                cause: document(row, 2)?,
            })
        })
        .backend()?
        .collect::<Result<_, _>>()
        .backend()
}

/// Whether an archived root had the name `name`, on whichever node it ran.
pub(super) fn was_root_name(
    connection: &Connection,
    name: &SessionName,
) -> Result<bool, StoreError> {
    connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM root_directory r JOIN root_archives a ON a.root = r.id
                           WHERE r.name = ?)",
            [name.as_str()],
            |row| row.get(0),
        )
        .backend()
}

/// The root of a row of [`ROOTS`], without the changes of its tree's holder.
fn root_record(row: &Row<'_>) -> rusqlite::Result<RootRecord> {
    let creation = Creation {
        id: text(row, 0)?,
        name: text(row, 1)?,
        parent: None,
        created_at: text(row, 2)?,
        binding: Binding::first(text(row, 3)?),
        profile: text(row, 4)?,
        working_dir: rows::working_dir(row, 5, 6)?,
    };
    let root = Root::try_from(creation).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(error))
    })?;
    Ok(RootRecord {
        root,
        holder_changes: Vec::new(),
        archived_at: optional_text(row, 7)?,
    })
}

/// The single writer that turns a [`TableWrite`] into control-plane SQL rows.
fn write(connection: &Connection, row: &TableWrite) -> Result<(), StoreError> {
    match row {
        TableWrite::Control(control_write) => match control_write.as_ref() {
            ControlWrite::Version(version) => found(connection, *version),
            ControlWrite::Member(record) => members::write(connection, record),
            ControlWrite::RemoveMember { node, removal } => {
                members::remove(connection, *node, removal)
            }
            ControlWrite::Reachability {
                node,
                addresses,
                relay,
            } => members::set_reachability(connection, *node, addresses, relay.as_ref()),
            ControlWrite::Uptime { node, uptime } => {
                members::set_uptime(connection, *node, *uptime)
            }
            ControlWrite::Vote { node, votes } => members::set_vote(connection, *node, *votes),
            ControlWrite::BeginAbsence { node, since } => {
                absences::begin(connection, *node, *since)
            }
            ControlWrite::EndAbsence { node, at } => absences::end(connection, *node, *at),
            ControlWrite::Root(root) => list_root(connection, root),
            ControlWrite::ChangeHolder { root, change } => change_holder(connection, *root, change),
            ControlWrite::ArchiveRoot { root, at } => archive_root(connection, *root, *at),
            ControlWrite::Account(record) => accounts::write(connection, record),
            ControlWrite::Registration(registration) => {
                registrations::write(connection, registration)
            }
            ControlWrite::Secret(secret) => secrets::write(connection, secret),
            ControlWrite::ResealSecret { name, sealed } => {
                secrets::reseal(connection, name, sealed)
            }
            ControlWrite::Memory(memory) => memories::write(connection, memory),
            ControlWrite::ForgetMemory(id) => memories::forget(connection, *id),
        },
        TableWrite::Decision(command, decision) => decisions::write(connection, *command, decision),
    }
}

fn found(connection: &Connection, version: SpaceVersion) -> Result<(), StoreError> {
    connection
        .execute(
            "INSERT INTO space(singleton, version) VALUES (1, ?)",
            [version.0],
        )
        .backend()?;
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
                creation.binding.node.to_string(),
                creation.profile.as_str(),
                creation.working_dir.node.to_string(),
                creation.working_dir.path_str(),
            ],
        )
        .backend()?;
    Ok(())
}

fn change_holder(
    connection: &Connection,
    root: SessionId,
    HolderChange { binding, cause }: &HolderChange,
) -> Result<(), StoreError> {
    connection
        .execute(
            "INSERT INTO holder_changes(root, epoch, node, cause) VALUES (?, ?, ?, ?)",
            params![
                root.to_string(),
                signed(binding.epoch.0)?,
                binding.node.to_string(),
                encode(cause)?,
            ],
        )
        .backend()?;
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
        .backend()?;
    Ok(())
}

/// The rows of the control plane the tables hold, laid out as [`Control::founded_writes`] does;
/// none before the Space is founded.
fn state_writes(connection: &Connection) -> Result<Vec<ControlWrite>, StoreError> {
    let Some(members) = founded_records(connection).map_err(FoundedError::into_store)? else {
        return Ok(Vec::new());
    };
    Ok(Control::founded_writes(
        SPACE_VERSION,
        members,
        roots(connection)?,
        accounts::read(connection)?.into_values(),
        registrations::read(connection, Numbers::All)?,
        secrets::read(connection)?,
        memories::read(connection)?,
    ))
}

/// Everything recorded so far, as the canonical sequence of rows that rebuilds the tables.
pub(super) fn snapshot(connection: &Connection) -> Result<Vec<TableWrite>, StoreError> {
    let mut rows: Vec<_> = state_writes(connection)?
        .into_iter()
        .map(|write| TableWrite::Control(Box::new(write)))
        .collect();
    let decisions = decisions::read(connection)?
        .into_iter()
        .map(|(command, decision)| TableWrite::Decision(command, decision));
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
    .backend()?;
    connection
        .execute_batch(
            "PRAGMA defer_foreign_keys = ON;
             DELETE FROM root_archives; DELETE FROM holder_changes; DELETE FROM root_directory;
             DELETE FROM space;",
        )
        .backend()?;
    decisions::clear(connection)?;
    accounts::clear(connection)?;
    absences::clear(connection)?;
    members::clear(connection)?;
    registrations::clear(connection)?;
    secrets::clear(connection)?;
    memories::clear(connection)?;
    for row in rows {
        write(connection, row)?;
    }
    Ok(record)
}
