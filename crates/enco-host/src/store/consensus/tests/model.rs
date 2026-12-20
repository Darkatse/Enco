//! The control plane as a value in memory: what the commands decided so far leave of it.
use crate::store::control::TableWrite;
use enco_core::CommandId;
use enco_space::{Command, Control, Decision};
use std::collections::{BTreeMap, BTreeSet};

/// The control plane as the commands decided so far leave it, folded through [`Control`] alone.
pub(super) struct Model {
    pub control: Control,
    decisions: BTreeMap<CommandId, Decision>,
}

impl Model {
    pub fn new() -> Self {
        Self {
            control: Control::default(),
            decisions: BTreeMap::new(),
        }
    }

    /// Decide `command` on everything decided before, and fold what accepting it adds; returns
    /// the decision, none for a command decided before.
    pub fn apply(&mut self, command: &Command) -> Option<Decision> {
        let already: BTreeSet<CommandId> = self.decisions.keys().copied().collect();
        let mut decided = self.control.apply([command], &already).unwrap();
        let (id, decision, _) = decided.pop()?;
        self.decisions.insert(id, decision.clone());
        Some(decision)
    }

    /// What the store's tables export when they hold exactly this.
    pub fn exported(&self) -> Vec<TableWrite> {
        let mut rows: Vec<_> = self
            .control
            .writes()
            .into_iter()
            .map(|write| TableWrite::Control(Box::new(write)))
            .collect();
        rows.extend(
            self.decisions
                .iter()
                .map(|(command, decision)| TableWrite::Decision(*command, decision.clone())),
        );
        rows
    }
}
