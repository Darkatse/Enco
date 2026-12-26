//! How commands about the owner's memories are decided.
use super::{ControlWrite, Founded};
use crate::{ForgetMemoryRejection, Outcome, SaveMemoryRejection, UpdateMemoryRejection};
use enco_core::{DateTime, Memory, MemoryId, Statement, Utc};

impl Founded {
    pub(super) fn save_memory(
        &self,
        id: MemoryId,
        text: &Statement,
        pinned: bool,
        at: DateTime<Utc>,
    ) -> Outcome<MemoryId, SaveMemoryRejection> {
        if self.memories.contains_key(&id) {
            return Outcome::Rejected(SaveMemoryRejection::AlreadyExists);
        }
        let saved = Memory {
            id,
            text: text.clone(),
            pinned,
            created_at: at,
            updated_at: at,
            rev: 1,
        };
        Outcome::Accepted {
            value: id,
            writes: vec![ControlWrite::Memory(saved)],
        }
    }

    pub(super) fn update_memory(
        &self,
        id: MemoryId,
        text: Option<&Statement>,
        pinned: Option<bool>,
        at: DateTime<Utc>,
    ) -> Outcome<(), UpdateMemoryRejection> {
        let Some(memory) = self.memories.get(&id) else {
            return Outcome::Rejected(UpdateMemoryRejection::UnknownMemory);
        };
        let text = text.unwrap_or(&memory.text);
        let pinned = pinned.unwrap_or(memory.pinned);
        if *text == memory.text && pinned == memory.pinned {
            return Outcome::Accepted {
                value: (),
                writes: Vec::new(),
            };
        }
        let corrected = Memory {
            id,
            text: text.clone(),
            pinned,
            created_at: memory.created_at,
            updated_at: at,
            rev: memory.rev + 1,
        };
        Outcome::Accepted {
            value: (),
            writes: vec![ControlWrite::Memory(corrected)],
        }
    }

    pub(super) fn forget_memory(&self, id: MemoryId) -> Outcome<(), ForgetMemoryRejection> {
        if !self.memories.contains_key(&id) {
            return Outcome::Rejected(ForgetMemoryRejection::UnknownMemory);
        }
        Outcome::Accepted {
            value: (),
            writes: vec![ControlWrite::ForgetMemory(id)],
        }
    }
}
