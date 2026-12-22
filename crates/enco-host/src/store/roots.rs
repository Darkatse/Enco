//! What the sender of a command about a root reads once the control plane has decided it.
//!
//! The decision and what follows from it are read in one transaction, from the tables that own
//! each fact: the decision and a root's archive from the control plane, a row and the halts an
//! archive brought from this node.
use super::{BackendResult, control, sessions};
use enco_core::{CommandId, Creation, NodeId, SessionId, SessionRef, WorkingDir};
use enco_kernel::{GivenRoot, NewRoot, StoreError};
use enco_space::{ArchiveRootRejection, Archived, CreateRootRejection, Root};
use rusqlite::Connection;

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

/// The root that the request `command` to create one was given, read on the node `node`.
///
/// An unarchived root has its row on the node it was created to run on, written by the
/// transaction that listed it; on every other node it is one another node holds. An archived
/// one may have no row: a node that never ran it gave it none.
pub(super) fn given(
    connection: &Connection,
    command: CommandId,
    node: NodeId,
) -> Result<GivenRoot, StoreError> {
    match control::create_root_decision(connection, command)? {
        Ok(root) if control::is_archived(connection, root)? => Ok(GivenRoot::Archived(root)),
        Ok(root) => {
            if let Some(row) = sessions::get(connection, root)? {
                return Ok(GivenRoot::Unarchived(row));
            }
            control::roots_elsewhere(connection, node)?
                .into_iter()
                .find(|held| held.id == root)
                .map(GivenRoot::Elsewhere)
                .ok_or_else(|| {
                    StoreError::backend(format!("root {root} has no row on the node that holds it"))
                })
        }
        Err(CreateRootRejection::AlreadyExists) => Err(StoreError::backend(format!(
            "command {command} offered a root identity that was already listed"
        ))),
    }
}

/// The Sessions archived on the node `node` by the archive of `root` requested by `command`, root
/// first.
pub(super) fn archived(
    connection: &Connection,
    command: CommandId,
    node: NodeId,
    root: SessionId,
) -> Result<Vec<SessionRef>, StoreError> {
    match control::archive_root_decision(connection, command)? {
        Ok(Archived::Now) => sessions::archived_with_root(connection, node, root),
        Ok(Archived::Already) => Ok(Vec::new()),
        Err(ArchiveRootRejection::UnknownRoot) => Err(StoreError::UnknownSession(root)),
    }
}
