//! What the control plane's roots bring this node: their rows and the halts of their archives,
//! written as it is applied, and what a command about a root came to.
//!
//! What a command came to is read in one transaction: the decision from the control plane, and the
//! halts an archive brought from this node.
use super::{
    BackendResult, SqliteStore, accept, changes::SessionTransaction, control, sessions, subtree,
};
use enco_core::{
    CommandId, Creation, DateTime, EventId, NodeId, SessionId, SessionRef, Utc, WorkingDir,
};
use enco_kernel::{NewRoot, SessionArchived, StoreError, SubmitError};
use enco_space::{
    ArchiveRootRejection, Archived, CommandBody, Control, CreateRootRejection, Root, RootRecord,
};
use rusqlite::Connection;

/// Make the Sessions of `node`, which is this node, follow the roots of `control`, in the
/// transaction that applied it.
///
/// Every unarchived root gets its row from its creation record. When this node holds the tree of an
/// archived root, each Session of it that no child's archive took gets the halt of that archive.
pub(super) fn align(
    tx: &mut SessionTransaction<'_>,
    node: NodeId,
    control: &Control,
) -> Result<(), StoreError> {
    let writes = enco_space::align(control, node, &sessions::node_sessions(tx)?);
    for root in &writes.roots {
        sessions::materialize(tx, root.creation())?;
    }
    subtree::write_halts(tx, &writes.halts)
}

impl SqliteStore {
    /// Have the control plane archive the root of `record`; returns the Sessions this node halted
    /// with it, the root first, or that the root was archived already.
    pub(super) async fn archive_root(
        &self,
        record: RootRecord,
        at: DateTime<Utc>,
    ) -> Result<Result<Vec<SessionRef>, SessionArchived>, SubmitError> {
        let RootRecord { root, archived_at } = record;
        // An archive is never undone, so what this node knows of one stays true.
        if archived_at.is_some() {
            let archived = self
                .database
                .read(move |connection| archived(connection, &root));
            return Ok(Err(archived.await?));
        }
        let node = self.member.node;
        let body = CommandBody::ArchiveRoot {
            root: root.id(),
            at,
        };
        self.decide(body, move |connection, command| {
            archive_outcome(connection, command, node, &root)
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

/// The Sessions `node`, which is this node, halted with the archive of `root` that `command` asked
/// for, root first, or that the root was archived before.
fn archive_outcome(
    connection: &Connection,
    command: CommandId,
    node: NodeId,
    root: &Root,
) -> Result<Result<Vec<SessionRef>, SessionArchived>, StoreError> {
    Ok(match control::archive_root_decision(connection, command)? {
        Ok(Archived::Now) => Ok(halted(connection, node, root)?),
        Ok(Archived::Already) => Err(archived(connection, root)?),
        Err(ArchiveRootRejection::UnknownRoot) => {
            return Err(StoreError::UnknownSession(root.id()));
        }
    })
}

/// The Sessions `node`, which is this node, halted with the archive of `root`, root first; none
/// when another node holds the tree.
///
/// They are those of the tree that were given the halt that archive brought. A halt is never
/// removed, so this reads the same at any later time.
fn halted(
    connection: &Connection,
    node: NodeId,
    root: &Root,
) -> Result<Vec<SessionRef>, StoreError> {
    if !root.held_by(node) {
        return Ok(Vec::new());
    }
    let mut halted = Vec::new();
    for session in sessions::node_sessions(connection)?.subtree(root.id()) {
        if accept::accepted(connection, EventId::archive_halt(root.id(), session))? {
            halted.push(session);
        }
    }
    sessions::references(connection, &halted)
}

/// The answer that `root` is archived, with its history when this node has it.
///
/// A node that applied the archive before it had a row for the root has none, whichever node held
/// it.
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
