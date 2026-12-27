//! What memory keeps in the store: the owner's memories, which the control plane decides.
use super::{FullNodeStore, control};
use enco_core::{CommandId, DateTime, Memory, MemoryId, Statement, Utc};
use enco_kernel::{StoreError, SubmitError};
use enco_space::{CommandBody, ForgetMemoryRejection, SaveMemoryRejection, UpdateMemoryRejection};
use rusqlite::Connection;

impl FullNodeStore {
    /// Every memory, in identity order.
    pub(crate) async fn memories(&self) -> Result<Vec<Memory>, StoreError> {
        self.database.read(control::memories::read).await
    }

    /// The pinned memories, in identity order.
    pub(crate) async fn pinned_memories(&self) -> Result<Vec<Memory>, StoreError> {
        self.database.read(control::memories::pinned).await
    }

    /// Have the control plane save a memory that says `text`, as the command `command`; the
    /// identity it has.
    pub(crate) async fn save_memory(
        &self,
        command: CommandId,
        text: Statement,
        pinned: bool,
        at: DateTime<Utc>,
    ) -> Result<MemoryId, SubmitError> {
        let body = CommandBody::SaveMemory {
            id: MemoryId::new(),
            text,
            pinned,
            at,
        };
        self.space.decide_as(command, body, saved).await
    }

    /// Have the control plane correct the memory `id`, as the command `command`; whether there is
    /// such a memory.
    ///
    /// What is given takes the place of what the memory had.
    pub(crate) async fn update_memory(
        &self,
        command: CommandId,
        id: MemoryId,
        text: Option<Statement>,
        pinned: Option<bool>,
        at: DateTime<Utc>,
    ) -> Result<bool, SubmitError> {
        let body = CommandBody::UpdateMemory {
            id,
            text,
            pinned,
            at,
        };
        self.space.decide_as(command, body, updated).await
    }

    /// Have the control plane forget the memory `id`, as the command `command`; whether there was
    /// such a memory.
    pub(crate) async fn forget_memory(
        &self,
        command: CommandId,
        id: MemoryId,
    ) -> Result<bool, SubmitError> {
        let body = CommandBody::ForgetMemory { id };
        self.space.decide_as(command, body, forgotten).await
    }

    /// What [`Self::save_memory`] came to as the command `command`; none when no decision on it is
    /// known here.
    pub(crate) async fn memory_saved_by(
        &self,
        command: CommandId,
    ) -> Result<Option<MemoryId>, StoreError> {
        self.space.decided(command, saved).await
    }

    /// What [`Self::update_memory`] came to as the command `command`; none when no decision on it
    /// is known here.
    pub(crate) async fn memory_updated_by(
        &self,
        command: CommandId,
    ) -> Result<Option<bool>, StoreError> {
        self.space.decided(command, updated).await
    }

    /// What [`Self::forget_memory`] came to as the command `command`; none when no decision on it
    /// is known here.
    pub(crate) async fn memory_forgotten_by(
        &self,
        command: CommandId,
    ) -> Result<Option<bool>, StoreError> {
        self.space.decided(command, forgotten).await
    }
}

/// The memory that `command` saved.
fn saved(connection: &Connection, command: CommandId) -> Result<MemoryId, StoreError> {
    control::save_memory_decision(connection, command)?.map_err(|rejection| match rejection {
        SaveMemoryRejection::AlreadyExists => StoreError::backend(format!(
            "command {command} offered the identity of a memory there was"
        )),
    })
}

/// Whether there was a memory for `command` to correct.
fn updated(connection: &Connection, command: CommandId) -> Result<bool, StoreError> {
    Ok(
        match control::update_memory_decision(connection, command)? {
            Ok(()) => true,
            Err(UpdateMemoryRejection::UnknownMemory) => false,
        },
    )
}

/// Whether there was a memory for `command` to forget.
fn forgotten(connection: &Connection, command: CommandId) -> Result<bool, StoreError> {
    Ok(
        match control::forget_memory_decision(connection, command)? {
            Ok(()) => true,
            Err(ForgetMemoryRejection::UnknownMemory) => false,
        },
    )
}
