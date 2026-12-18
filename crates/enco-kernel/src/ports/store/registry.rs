//! Durable registry facts: registered intent and this node's references, with the write of each.
//!
//! The control plane records a registration of the Space's intent, and a node follows through
//! it once what it then runs is admitted there. A node records the registrations of its own
//! intent by itself.
use enco_core::*;
use std::collections::BTreeMap;

/// Durable facts; compiled code and admission are projections of them.
#[derive(Default, Clone)]
pub struct RegistryState {
    /// The registrations the control plane has accepted, as far as this node has applied it; a
    /// member that applied as far holds the same.
    pub intent: AcceptedIntent,
    /// What runs on this node and how it fared.
    pub node: NodeState,
    /// The registrations of this node's own intent, which no other node holds.
    pub node_intent: NodeIntent,
}

/// The registrations of one node's own intent, in the order the node counted them.
#[derive(Default, Clone)]
pub struct NodeIntent {
    /// Each registration by its identity.
    pub registrations: BTreeMap<NodeRegistrationId, NodeRegistration>,
}

/// Accepted changes and the content they brought; identities derive from registrations, so
/// every node agrees on them.
#[derive(Default, Clone)]
pub struct AcceptedIntent {
    /// Accepted changes in structural order.
    pub registrations: BTreeMap<RegistrationId, RegistrationRecord>,
    /// Immutable plugin content, by the registration that brought it.
    pub generations: BTreeMap<GenerationId, GenerationRecord>,
    /// Immutable configuration content, by the registration that brought it.
    pub configurations: BTreeMap<RegistrationId, ConfigGeneration>,
    /// The standing instructions each registration changed; no entry for one that changed none.
    pub instructions: BTreeMap<RegistrationId, InstructionsChanges>,
}

impl AcceptedIntent {
    /// Add an accepted registration with the content it brought.
    pub fn record(&mut self, registration: Registration) {
        let (record, generations, configuration, instructions) = registration.into_parts();
        self.generations.extend(
            generations
                .into_iter()
                .map(|generation| (generation.id, generation)),
        );
        self.configurations.extend(
            configuration
                .into_iter()
                .map(|configuration| (configuration.registration, configuration)),
        );
        if !instructions.is_empty() {
            self.instructions.insert(record.id, instructions);
        }
        self.registrations.insert(record.id, record);
    }
}

impl FromIterator<Registration> for AcceptedIntent {
    fn from_iter<I: IntoIterator<Item = Registration>>(registrations: I) -> Self {
        let mut intent = Self::default();
        for registration in registrations {
            intent.record(registration);
        }
        intent
    }
}

/// This node's references and observations; another node keeps its own.
#[derive(Default, Clone)]
pub struct NodeState {
    /// Each plugin's name, current code and rollback target on this node.
    pub plugins: BTreeMap<PluginId, PluginRecord>,
    /// Each generation's trial, health or failure on this node, with the code it ran.
    pub health: BTreeMap<GenerationCode, Health>,
    /// Registration of the configuration that runs, absent only before initial registration.
    pub configuration: Option<RegistrationId>,
    /// What each follow replaced on this node, by the registration it followed through, read
    /// by the owner's rollback.
    ///
    /// Every follow has an entry, so the last key is the registration this node has followed
    /// through, and the one before a key is where that follow started.
    pub replaced: BTreeMap<RegistrationId, Replaced>,
}

/// The references one follow replaced on this node, so the owner can restore them here.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Replaced {
    /// For each plugin whose name it moved: the registration whose name ran before, absent for a
    /// plugin that had none.
    pub names: BTreeMap<PluginId, Option<RegistrationId>>,
    /// The configuration that ran before, when it activated another over it.
    pub configuration: Option<RegistrationId>,
}

/// How the control plane decided a registration offered to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegistrationDecision {
    /// It was recorded, and is now the latest.
    Accepted {
        /// The number it carried.
        registration: RegistrationId,
    },
    /// Nothing was recorded: its number does not follow the latest registration.
    NotNext,
}

/// What one follow writes on this node: its references move to what the registrations through
/// `through` leave registered, and the node records what they replaced.
///
/// A follow may pass several registrations at once. Those between are not run here, so nothing
/// is written of them: neither a trial nor what they would have replaced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FollowWrite {
    /// The registration followed through: an accepted one after the last this node followed
    /// through.
    pub through: RegistrationId,
    /// Final references for each plugin whose reference it moves.
    pub plugins: Vec<PluginRecord>,
    /// The generations this node runs from now on and has not run before, each of which starts
    /// on trial here.
    pub trials: Vec<GenerationCode>,
    /// The registration whose configuration runs from now on, when the follow changes it.
    pub configuration: Option<RegistrationId>,
    /// What these writes replaced here.
    pub replaced: Replaced,
}

/// Recovery and aligning move this node's references; neither creates new intent.
#[derive(Default, Clone)]
pub struct ActivationWrite {
    /// Final references for affected identities.
    pub plugins: Vec<PluginRecord>,
    /// Configuration to activate, or leave unchanged when absent.
    pub configuration: Option<RegistrationId>,
    /// Generations tried here for the first time.
    ///
    /// They are those a moved reference starts on trial, and those aligning found unable to
    /// run for a plugin about to recover, which are also in `failed`.
    pub trials: Vec<GenerationCode>,
    /// Attributable failures observed while recovering or aligning.
    pub failed: Vec<(GenerationCode, Failure)>,
    /// Optional Session input committed with automatic recovery.
    pub event: Option<Event>,
}
