//! Opening the store's database: the hold that makes its store the only one, and the schema of
//! a new database.
//!
//! The database keeps the node's identity, what it was created to do, whether the node knows that
//! it was removed from its Space, the uptime it declared last, and its safe mode.
//! Everything else in the store is read and written through it.
use super::{BackendResult, OpenStoreError, changes::ChangeSenders, encode, rows};
use crate::sqlite::{self, OpenError, Ordered, document};
use enco_core::{CommandId, NodeId, Uptime};
use enco_kernel::StoreError;
use rusqlite::{Connection, ErrorCode, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::{path::Path, time::Duration};

/// The store's format version, written as `PRAGMA user_version` and required when opening.
///
/// It covers the SQLite schema and the JSON kept in it, such as plan records and connection
/// state. A database of any other version is refused and left as it is.
const SCHEMA_VERSION: u32 = 30;

/// The store's connection, with the node it is of, where it tells which Sessions it changed, and
/// the hold that keeps every other store off its database.
///
/// A database belongs to one replica. The hold lasts as long as the connection, which the
/// replica's tasks keep until they have stopped, so the next store finds no replica still writing.
pub(crate) struct Database {
    pub(crate) connection: Connection,
    /// The node whose store this is, whose identity the database keeps.
    pub(super) node: NodeId,
    pub(super) change_senders: ChangeSenders,
    _hold: Connection,
}

/// Take the hold on the database at `path`: an exclusive transaction, never ended, on an empty
/// SQLite database beside it.
///
/// SQLite's file lock keeps out every other holder, in this process and in others. It ends when
/// the connection closes or the process dies, and a child process does not inherit it.
fn hold(path: &Path) -> Result<Connection, OpenStoreError> {
    let mut beside = path.as_os_str().to_owned();
    beside.push(".lock");
    let hold = Connection::open(beside).backend()?;
    // Another holder is an answer, not something to wait out.
    hold.busy_timeout(Duration::ZERO).backend()?;
    match hold.execute_batch("BEGIN EXCLUSIVE") {
        Ok(()) => Ok(hold),
        Err(rusqlite::Error::SqliteFailure(failure, _))
            if failure.code == ErrorCode::DatabaseBusy =>
        {
            Err(OpenStoreError::InUse)
        }
        Err(error) => Err(StoreError::backend(error).into()),
    }
}

/// What a store's database was created to do, recorded once by the first command that founds
/// or joins a Space with it.
///
/// It decides what the node's replica may do before it has heard from another: only the replica
/// of a database created to found a Space forms the Space's Raft group by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreatedTo {
    /// Found a Space, whose first member its node is.
    Found,
    /// Join a Space that exists, whose log its node takes from the members.
    Join(JoinAs),
}

/// What a node joins a Space as: the kind of member it is to be, before it has the keys that kind
/// takes.
///
/// It is recorded before the node first asks to join, and holds for every later try. The Space's
/// secrets are sealed to a full node as it asks, and the log keeps them even when the join is
/// refused, so a node that asked as a full node never becomes a witness.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoinAs {
    /// To run Sessions: it asks with a key that the Space's secrets are sealed to.
    FullNode,
    /// To vote alone: it has no such key, and gets no secret.
    Witness,
}

impl CreatedTo {
    const ALL: [Self; 3] = [
        Self::Found,
        Self::Join(JoinAs::FullNode),
        Self::Join(JoinAs::Witness),
    ];

    fn as_str(self) -> &'static str {
        match self {
            Self::Found => "found",
            Self::Join(JoinAs::FullNode) => "join_as_full_node",
            Self::Join(JoinAs::Witness) => "join_as_witness",
        }
    }
}

/// Open the database at `path` under its hold, creating its schema and node identity when new.
pub(super) fn open(path: &Path) -> Result<Database, OpenStoreError> {
    let hold = hold(path)?;
    let connection = sqlite::open(path, SCHEMA_VERSION, |tx| {
        tx.execute_batch(include_str!("schema.sql"))?;
        tx.execute(
            "INSERT INTO meta(key,value) VALUES ('node_id',?),('safe_mode','0')",
            [NodeId::new().to_string()],
        )?;
        Ok(())
    })
    .map_err(|error| match error {
        OpenError::Version(found) => OpenStoreError::SchemaVersion {
            found,
            expected: SCHEMA_VERSION,
        },
        OpenError::Sqlite(error) => StoreError::backend(error).into(),
    })?;
    let node = connection
        .query_row("SELECT value FROM meta WHERE key='node_id'", [], |r| {
            rows::text(r, 0)
        })
        .backend()?;
    Ok(Database {
        connection,
        node,
        change_senders: ChangeSenders::default(),
        _hold: hold,
    })
}

/// Record that the database was created to do `this`, unless what it was created to do is
/// recorded already; returns what is recorded.
pub(super) fn create_to(connection: &Connection, this: CreatedTo) -> Result<CreatedTo, StoreError> {
    connection
        .execute(
            "INSERT INTO meta(key,value) VALUES ('created_to',?) ON CONFLICT(key) DO NOTHING",
            [this.as_str()],
        )
        .backend()?;
    created_to(connection)?
        .ok_or_else(|| StoreError::backend("what the database was created to do is lost"))
}

/// What the database was created to do; none while no command has founded or joined a Space
/// with it.
pub(super) fn created_to(connection: &Connection) -> Result<Option<CreatedTo>, StoreError> {
    let value: Option<String> = connection
        .query_row("SELECT value FROM meta WHERE key='created_to'", [], |r| {
            r.get(0)
        })
        .optional()
        .backend()?;
    let Some(value) = value else {
        return Ok(None);
    };
    CreatedTo::ALL
        .into_iter()
        .find(|created_to| created_to.as_str() == value)
        .ok_or_else(|| StoreError::backend("invalid created_to value"))
        .map(Some)
}

/// Record that this node was removed from its Space, which nothing takes back.
pub(super) fn record_removal(connection: &Connection) -> Result<(), StoreError> {
    connection
        .execute(
            "INSERT INTO meta(key,value) VALUES ('removed','1') ON CONFLICT(key) DO NOTHING",
            [],
        )
        .backend()?;
    Ok(())
}

/// Whether this node knows that it was removed from its Space.
pub(super) fn is_removed(connection: &Connection) -> Result<bool, StoreError> {
    connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM meta WHERE key='removed')",
            [],
            |row| row.get(0),
        )
        .backend()
}

/// The uptime this node declared of itself last; the decision on its command tells what came of it.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub(super) struct DeclaredUptime {
    /// The command that declares it.
    pub command: CommandId,
    pub uptime: Uptime,
}

/// Record what this node is about to declare, or with none that nothing came of it.
///
/// It is written before the command is handed over, so a node that starts again in between still
/// knows. There is room for one: the command of the last is to be decided before another is written.
pub(super) fn set_declared_uptime(
    connection: &Connection,
    declared: Option<&DeclaredUptime>,
) -> Result<(), StoreError> {
    connection
        .execute("DELETE FROM meta WHERE key='declared_uptime'", [])
        .backend()?;
    if let Some(declared) = declared {
        connection
            .execute(
                "INSERT INTO meta(key,value) VALUES ('declared_uptime',?)",
                [encode(declared)?],
            )
            .backend()?;
    }
    Ok(())
}

/// What [`set_declared_uptime`] recorded last.
pub(super) fn declared_uptime(
    connection: &Connection,
) -> Result<Option<DeclaredUptime>, StoreError> {
    connection
        .query_row(
            "SELECT value FROM meta WHERE key='declared_uptime'",
            [],
            |row| document(row, 0),
        )
        .optional()
        .backend()
}

/// Whether the owner turned safe mode on for this node.
pub(super) fn safe_mode(connection: &Connection) -> Result<bool, StoreError> {
    let value: String = connection
        .query_row("SELECT value FROM meta WHERE key='safe_mode'", [], |r| {
            r.get(0)
        })
        .backend()?;
    match value.as_str() {
        "0" => Ok(false),
        "1" => Ok(true),
        _ => Err(StoreError::backend("invalid safe_mode value")),
    }
}

pub(super) fn set_safe_mode(connection: &Connection, enabled: bool) -> Result<(), StoreError> {
    connection
        .execute(
            "UPDATE meta SET value=? WHERE key='safe_mode'",
            [if enabled { "1" } else { "0" }],
        )
        .backend()?;
    Ok(())
}

impl Ordered<Database> {
    /// Run `read` in one read transaction, so the statements of one answer see one state.
    pub(crate) async fn read<T: Send + 'static>(
        &self,
        read: impl FnOnce(&Connection) -> Result<T, StoreError> + Send + 'static,
    ) -> Result<T, StoreError> {
        self.write(move |database| {
            let tx = database.connection.transaction().backend()?;
            read(&tx)
        })
        .await
    }

    /// Run `write`, which may change what the database holds and commits what it changed.
    pub(crate) async fn write<T: Send + 'static>(
        &self,
        write: impl FnOnce(&mut Database) -> Result<T, StoreError> + Send + 'static,
    ) -> Result<T, StoreError> {
        self.run(write).await.backend()?
    }
}
