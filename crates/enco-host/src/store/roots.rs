//! What the control plane's roots bring this node: their rows and the halts of their archives,
//! written as it is applied, and what a command about a root came to.
use super::{
    BackendResult, FullNodeStore, changes::SessionTransaction, control, sessions, subtree,
};
use enco_core::{Binding, CommandId, Creation, DateTime, NodeId, SessionId, Utc, WorkingDir};
use enco_kernel::{NewRoot, SessionArchived, StoreError, SubmitError};
use enco_space::{
    ArchiveRootRejection, Archived, CommandBody, Control, CreateRootRejection, Root, RootRecord,
};
use rusqlite::Connection;

/// Make this node's Sessions follow the roots of `control`, in the transaction that applied it.
///
/// Every unarchived root gets its row from its creation record, and every Session of a tree this
/// node holds that is to stop gets its halt.
pub(super) fn align(tx: &mut SessionTransaction<'_>, control: &Control) -> Result<(), StoreError> {
    let writes = enco_space::align(control, tx.node(), &sessions::node_sessions(tx)?);
    for root in &writes.roots {
        sessions::materialize(tx, root.creation())?;
    }
    subtree::write_halts(tx, &writes.halts)
}

impl FullNodeStore {
    /// Have the control plane archive the root of `record`, or answer that it was archived already.
    pub(super) async fn archive_root(
        &self,
        record: RootRecord,
        at: DateTime<Utc>,
    ) -> Result<Result<(), SessionArchived>, SubmitError> {
        let RootRecord {
            root, archived_at, ..
        } = record;
        // An archive is never undone, so what this node knows of one stays true.
        if archived_at.is_some() {
            let archived = self
                .database
                .read(move |connection| archived(connection, &root));
            return Ok(Err(archived.await?));
        }
        let body = CommandBody::ArchiveRoot {
            root: root.id(),
            at,
        };
        self.space
            .decide(body, move |connection, command| {
                archive_outcome(connection, command, &root)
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
        binding: Binding::first(node),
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

/// That the request `command` archived `root`, or that it was archived before.
fn archive_outcome(
    connection: &Connection,
    command: CommandId,
    root: &Root,
) -> Result<Result<(), SessionArchived>, StoreError> {
    Ok(match control::archive_root_decision(connection, command)? {
        Ok(Archived::Now) => Ok(()),
        Ok(Archived::Already) => Err(archived(connection, root)?),
        Err(ArchiveRootRejection::UnknownRoot) => {
            return Err(StoreError::UnknownSession(root.id()));
        }
    })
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
