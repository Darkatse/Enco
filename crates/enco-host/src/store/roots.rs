//! Archiving a root, and what this node reads of one: what a command about it came to, and that it
//! is archived.
//!
//! The decision and what follows from it are read in one transaction: the decision from the control
//! plane, and the halts an archive brought from this node.
use super::{BackendResult, SqliteStore, control, sessions};
use enco_core::{CommandId, Creation, DateTime, NodeId, SessionId, SessionRef, Utc, WorkingDir};
use enco_kernel::{NewRoot, SessionArchived, StoreError, SubmitError};
use enco_space::{
    ArchiveRootRejection, Archived, CommandBody, CreateRootRejection, Root, RootRecord,
};
use rusqlite::Connection;

impl SqliteStore {
    /// Have the control plane archive the root of `record`; returns the Sessions the archive took
    /// on this node, the root first, or that the root was archived already.
    pub(super) async fn archive_root(
        &self,
        record: RootRecord,
        at: DateTime<Utc>,
    ) -> Result<Result<Vec<SessionRef>, SessionArchived>, SubmitError> {
        let RootRecord { root, archived_at } = record;
        // An archive is never undone, so what this node knows of one stays true.
        if archived_at.is_some() {
            let archived = self.read(move |connection| archived(connection, &root));
            return Ok(Err(archived.await?));
        }
        let node = self.member.node;
        let body = CommandBody::ArchiveRoot {
            root: root.id(),
            at,
        };
        self.decide(body, move |connection, command| {
            taken(connection, command, node, &root)
        })
        .await
    }
}

/// Turn a kernel `NewRoot` request into the control-plane `Root` for `node` and `working_dir`.
pub(super) fn new_root(
    root: NewRoot,
    node: NodeId,
    working_dir: WorkingDir,
) -> Result<Root, StoreError> {
    Root::try_from(Creation {
        id: root.id,
        name: root.name,
        parent: None,
        created_at: root.created_at,
        node,
        profile: root.profile,
        working_dir,
    })
    .backend()
}

/// The root that the request `command` to create one was given.
pub(super) fn given(connection: &Connection, command: CommandId) -> Result<SessionId, StoreError> {
    control::create_root_decision(connection, command)?.map_err(|rejection| match rejection {
        CreateRootRejection::AlreadyExists => StoreError::backend(format!(
            "command {command} offered a root identity that was already listed"
        )),
    })
}

/// What the archive of `root` requested by `command` took on the node `node`, root first, or that
/// another archive took it before.
fn taken(
    connection: &Connection,
    command: CommandId,
    node: NodeId,
    root: &Root,
) -> Result<Result<Vec<SessionRef>, SessionArchived>, StoreError> {
    Ok(match control::archive_root_decision(connection, command)? {
        Ok(Archived::Now) => Ok(sessions::archived_with_root(connection, node, root.id())?),
        Ok(Archived::Already) => Err(archived(connection, root)?),
        Err(ArchiveRootRejection::UnknownRoot) => {
            return Err(StoreError::UnknownSession(root.id()));
        }
    })
}

/// The answer that `root` is archived, with its history when this node has it.
///
/// A node that never ran it has none, which may be the node it was created to run on.
pub(super) fn archived(
    connection: &Connection,
    root: &Root,
) -> Result<SessionArchived, StoreError> {
    let here = sessions::committed(connection, root.id())?;
    Ok(SessionArchived {
        name: root.name().clone(),
        ids: here.map(|session| session.id).into_iter().collect(),
    })
}
