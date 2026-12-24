//! What moves on this node, and the write that makes it so.
//!
//! A follow and aligning say only which plugins and which configuration move. What the node
//! keeps of a move, its rollback targets, its trials and what a follow replaced, is worked out
//! here, when it is written.
use super::*;
use crate::{FollowWrite, ReferenceWrite, Replaced};

/// What is to be other than it is on this node.
#[derive(Clone)]
pub(super) struct Moves {
    /// The plugins that move, each under the name and on the code it moves to.
    pub plugins: BTreeMap<PluginId, PluginRecord>,
    /// The registration whose configuration is to run, when that changes.
    pub configuration: Option<RegistrationId>,
}

impl State {
    /// The write that takes this node through `through` with `moves`, and what it replaces here.
    pub fn follow_write(&self, through: RegistrationId, moves: Moves) -> FollowWrite {
        let names = moves.plugins.values().filter_map(|plugin| {
            let previous = self.reference(plugin.id).named_by;
            (plugin.named_by != previous).then_some((plugin.id, previous))
        });
        let previous = self.node.configuration;
        FollowWrite {
            through,
            replaced: Replaced {
                names: names.collect(),
                configuration: previous.filter(|_| moves.configuration.is_some()),
            },
            references: self.reference_write(moves),
        }
    }

    /// The write that makes `moves`, as the health of the code stands at this moment.
    ///
    /// The code a plugin leaves becomes its rollback target when it may serve as one: only what
    /// this node ran can be one, whatever registrations a follow passed. A generation whose
    /// health on this node is not known goes on trial.
    pub fn reference_write(&self, moves: Moves) -> ReferenceWrite {
        let mut plugins: Vec<_> = moves.plugins.into_values().collect();
        let mut trials = Vec::new();
        for plugin in &mut plugins {
            let runs = self.reference(plugin.id);
            if plugin.active == runs.active {
                continue;
            }
            plugin.rollback_target = self.next_rollback(&runs);
            let generation = plugin.active_code().and_then(|code| code.generation());
            trials.extend(generation.filter(|code| !self.node.health.contains_key(code)));
        }
        ReferenceWrite {
            plugins,
            configuration: moves.configuration,
            trials,
        }
    }

    /// The rollback target of a plugin that leaves the code `runs` names.
    ///
    /// It is that code when it may serve as one, factory code always and a generation once healthy
    /// on this node; otherwise the target the plugin had stays.
    fn next_rollback(&self, runs: &PluginRecord) -> Option<PluginActivation> {
        let serves = |active: PluginActivation| match active.code().generation(runs.id) {
            None => true,
            Some(code) => self.node.health.get(&code) == Some(&Health::Healthy),
        };
        match runs.active {
            Some(active) if serves(active) => Some(active),
            _ => runs.rollback_target,
        }
    }
}
