//! The commands about memories.
use super::{Model, Script};
use enco_core::{MemoryId, Statement};
use enco_space::CommandBody;
use rand::RngExt;

impl Script {
    /// A memory saved, corrected or forgotten: mostly corrected or forgotten where there is one, and
    /// saved under a new identity, and at times the other way about, which the control plane
    /// rejects.
    pub(super) fn memory(&mut self, model: &Model) -> CommandBody {
        match self.rng.random_range(0..5) {
            0 | 1 => CommandBody::SaveMemory {
                id: self.memory_id(model, 1),
                text: self.statement(),
                pinned: self.rng.random_bool(0.5),
                at: self.time(),
            },
            2 | 3 => CommandBody::UpdateMemory {
                id: self.memory_id(model, 7),
                text: self.rng.random_bool(0.6).then(|| self.statement()),
                pinned: self.rng.random_bool(0.5).then_some(true),
                at: self.time(),
            },
            _ => CommandBody::ForgetMemory {
                id: self.memory_id(model, 7),
            },
        }
    }

    /// The identity of a memory there is, `known` times in eight, and otherwise of none.
    fn memory_id(&mut self, model: &Model, known: u32) -> MemoryId {
        let memories: Vec<_> = model.control.memories().map(|memory| memory.id).collect();
        match self.pick(&memories) {
            Some(memory) if self.rng.random_range(0..8) < known => *memory,
            _ => self.id(),
        }
    }

    /// What a memory says. It spans lines and is not ASCII: a store that normalized it would hand
    /// back another.
    fn statement(&mut self) -> Statement {
        self.drawn += 1;
        format!("主人的第 {} 件事\nnoted", self.drawn)
            .parse()
            .unwrap()
    }
}
