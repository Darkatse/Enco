//! The control plane's own tables: the Space's version, the root directory with the archives of
//! roots, the registrations, and how each command was decided.
//!
//! They change only when commands are applied in log order or a snapshot is installed, inside
//! the transaction the state machine commits.
pub(super) mod registrations;

use super::{backend, encode, rows};
use crate::sqlite::{document, optional_text, text, timestamp};
use enco_core::{CommandId, Creation, DateTime, Registration, SessionId, Utc};
use enco_kernel::StoreError;
use enco_space::{
    Command, Control, ControlWrite, Decision, Listing, Root, SPACE_VERSION, SpaceVersion,
};
use registrations::Numbers;
use rusqlite::{Connection, OptionalExtension, Row, params};

/// Everything the control plane has recorded, in one fixed order: what a node installs in place
/// of the log that led to it.
///
/// It names no version: a host speaks one, and installs only what a host of the same version
/// built.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Snapshot {
    /// The Space's records; absent until it is founded.
    pub(super) space: Option<Records>,
    /// How each command was decided, in the order of the commands' identities.
    pub(super) decisions: Vec<(CommandId, Decision)>,
}

/// What a founded Space has recorded besides its decisions.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Records {
    /// The root directory, in identity order.
    pub(super) roots: Vec<Listing>,
    /// The registrations, in the order accepted.
    pub(super) registrations: Vec<Registration>,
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

/// Decide `commands` in log order and write each decision with the rows it adds; returns the
/// control plane as it then is.
pub(super) fn apply(connection: &Connection, commands: &[&Command]) -> Result<Control, StoreError> {
    let mut control = load(connection, commands)?;
    for command in commands {
        if let Some(decided) = control.apply(command) {
            decide(connection, command.id, &decided.decision)?;
            for write in &decided.writes {
                record(connection, write)?;
            }
        }
    }
    Ok(control)
}

/// How `command` was decided.
///
/// Its sender reads this once the command is applied, so a command without a decision is a fault
/// of this store.
pub(super) fn decision(
    connection: &Connection,
    command: CommandId,
) -> Result<Decision, StoreError> {
    decided(connection, command)?
        .ok_or_else(|| backend(format!("command {command} was applied without a decision")))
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

/// Whether the control plane has archived the listed root `root`.
pub(super) fn archived(connection: &Connection, root: SessionId) -> Result<bool, StoreError> {
    connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM root_archives WHERE root = ?)",
            [root.to_string()],
            |row| row.get(0),
        )
        .map_err(backend)
}

/// A decision the sender of `command` has no reading for: the control plane rejected what this
/// store built, or decided another kind of command under the identity.
pub(super) fn unexpected(command: CommandId, decision: &Decision) -> StoreError {
    backend(format!("command {command} was decided as {decision:?}"))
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
    if !founded(connection)? {
        return Ok(Control::unfounded(decided));
    }
    Ok(Control::founded(
        roots(connection)?,
        registrations::latest(connection)?,
        decided,
    ))
}

/// The root directory, in identity order, each root with its archive.
fn roots(connection: &Connection) -> Result<Vec<Listing>, StoreError> {
    connection
        .prepare(
            "SELECT r.id,r.name,r.created_at,r.node,r.profile,r.working_dir_node,r.working_dir_path,a.at
             FROM root_directory r LEFT JOIN root_archives a ON a.root = r.id ORDER BY r.id",
        )
        .map_err(backend)?
        .query_map([], listing)
        .map_err(backend)?
        .collect::<Result<_, _>>()
        .map_err(backend)
}

fn listing(row: &Row<'_>) -> rusqlite::Result<Listing> {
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
    Ok(Listing {
        root,
        archived_at: optional_text(row, 7)?,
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
        ControlWrite::Version(version) => found(connection, *version),
        ControlWrite::Root(root) => list(connection, root),
        ControlWrite::Archive { root, at } => archive(connection, *root, *at),
        ControlWrite::Registration(registration) => registrations::write(connection, registration),
    }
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

/// Enter a root in the directory.
fn list(connection: &Connection, root: &Root) -> Result<(), StoreError> {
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

/// Record the archive of a listed root.
fn archive(connection: &Connection, root: SessionId, at: DateTime<Utc>) -> Result<(), StoreError> {
    connection
        .execute(
            "INSERT INTO root_archives(root, at) VALUES (?, ?)",
            params![root.to_string(), timestamp(at)],
        )
        .map_err(backend)?;
    Ok(())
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
    let space = if founded(connection)? {
        Some(Records {
            roots: roots(connection)?,
            registrations: registrations::read(connection, Numbers::All)?,
        })
    } else {
        None
    };
    Ok(Snapshot { space, decisions })
}

/// Replace everything recorded with `snapshot`; returns the control plane as it then is.
///
/// What this node runs refers to registrations, so the references are checked when the
/// transaction commits: a snapshot that lacks one a reference names fails to install.
pub(super) fn install(connection: &Connection, snapshot: &Snapshot) -> Result<Control, StoreError> {
    connection
        .execute_batch(
            "PRAGMA defer_foreign_keys = ON;
             DELETE FROM decisions; DELETE FROM root_archives; DELETE FROM root_directory;
             DELETE FROM space;",
        )
        .map_err(backend)?;
    registrations::clear(connection)?;
    for (command, decision) in &snapshot.decisions {
        decide(connection, *command, decision)?;
    }
    let Some(Records {
        roots,
        registrations,
    }) = &snapshot.space
    else {
        return Ok(Control::unfounded([]));
    };
    found(connection, SPACE_VERSION)?;
    for Listing { root, archived_at } in roots {
        list(connection, root)?;
        if let Some(at) = archived_at {
            archive(connection, root.id(), *at)?;
        }
    }
    for registration in registrations {
        registrations::write(connection, registration)?;
    }
    Ok(Control::founded(
        roots.iter().cloned(),
        registrations.last().map(Registration::id),
        [],
    ))
}
