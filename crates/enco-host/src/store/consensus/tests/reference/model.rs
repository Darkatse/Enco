//! The control plane as a value in memory: what the commands decided so far leave of it.
use crate::store::control::{Records, Snapshot};
use enco_core::*;
use enco_space::{Command, Control, ControlWrite, Decision, Listing};
use std::collections::BTreeMap;

/// The control plane as the commands decided so far leave it.
pub(super) struct Model {
    pub control: Control,
    pub founded: bool,
    pub roots: BTreeMap<SessionId, Listing>,
    pub registrations: Vec<Registration>,
    decisions: BTreeMap<CommandId, Decision>,
}

impl Model {
    pub fn new() -> Self {
        Self {
            control: Control::unfounded([]),
            founded: false,
            roots: BTreeMap::new(),
            registrations: Vec::new(),
            decisions: BTreeMap::new(),
        }
    }

    /// Decide `command` on everything decided before, and keep what the decision adds; returns
    /// the decision, none for a command decided before.
    pub fn apply(&mut self, command: &Command) -> Option<Decision> {
        let decided = self.control.apply(command)?;
        self.decisions.insert(command.id, decided.decision.clone());
        for write in decided.writes {
            match write {
                ControlWrite::Version(_) => self.founded = true,
                ControlWrite::Root(root) => {
                    let listing = Listing {
                        root,
                        archived_at: None,
                    };
                    self.roots.insert(listing.root.id(), listing);
                }
                ControlWrite::Archive { root, at } => {
                    self.roots.get_mut(&root).unwrap().archived_at = Some(at);
                }
                ControlWrite::Registration(registration) => self.registrations.push(registration),
            }
        }
        Some(decided.decision)
    }

    /// What the store's tables export when they hold exactly this.
    pub fn exported(&self) -> Snapshot {
        Snapshot {
            space: self.founded.then(|| Records {
                roots: self.roots.values().cloned().collect(),
                registrations: self.registrations.clone(),
            }),
            decisions: self
                .decisions
                .iter()
                .map(|(command, decision)| (*command, decision.clone()))
                .collect(),
        }
    }
}
