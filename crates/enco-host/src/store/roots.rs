//! What the sender of a command about a root reads once the control plane has decided it.
//!
//! The decision and what follows from it are read in one transaction, from the tables that own
//! each fact: the decision and a root's archive from the control plane, a row and the halts an
//! archive brought from this node.
use super::{backend, control, sessions};
use enco_core::{CommandId, SessionId, SessionRef};
use enco_kernel::{GivenRoot, StoreError};
use enco_space::{Decision, Rejection};
use rusqlite::Connection;

/// The root that the request `command` to create one was given.
///
/// An unarchived root was created to run on this node while the Space has one node, so it has
/// its row here. An archived one may have none: a node that never ran it gave it no row.
pub(super) fn given(connection: &Connection, command: CommandId) -> Result<GivenRoot, StoreError> {
    match control::decision(connection, command)? {
        Decision::Root { root } if control::archived(connection, root)? => {
            Ok(GivenRoot::Archived(root))
        }
        Decision::Root { root } => sessions::get(connection, root)?
            .map(GivenRoot::Unarchived)
            .ok_or_else(|| backend(format!("root {root} has no row on this node"))),
        decision => Err(control::unexpected(command, &decision)),
    }
}

/// The Sessions that the archive of `root` requested by `command` took, root first.
pub(super) fn taken(
    connection: &Connection,
    command: CommandId,
    root: SessionId,
) -> Result<Vec<SessionRef>, StoreError> {
    match control::decision(connection, command)? {
        Decision::Archived => sessions::taken_with(connection, root),
        Decision::AlreadyArchived => Ok(Vec::new()),
        Decision::Rejected {
            reason: Rejection::UnknownRoot,
        } => Err(StoreError::UnknownSession(root)),
        decision => Err(control::unexpected(command, &decision)),
    }
}
