//! One node's references to the code its plugins run, which registrations move and recovery
//! restores.
use crate::{CodeRef, ContentHash, PluginCode, PluginId, RegistrationId};
use serde::{Deserialize, Serialize};

/// One node's mutable references for a plugin, owned exclusively by the registry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginRecord {
    /// Immutable installation identity; names may change or be reused.
    pub id: PluginId,
    /// This identity's current name row, including a row recording removal.
    pub named_by: Option<RegistrationId>,
    /// Code used for new calls; absence means the plugin is stopped.
    pub active: Option<PluginActivation>,
    /// Retained healthy code available for mechanical recovery.
    pub rollback_target: Option<PluginActivation>,
}

impl PluginRecord {
    /// The code used for new calls; none while the plugin is stopped.
    pub fn active_code(&self) -> Option<CodeRef> {
        Some(CodeRef {
            plugin: self.id,
            code: self.active?.code(),
        })
    }
}

/// A plugin's current or retained code on this node, with the registration that wrote it.
///
/// A reference names the factory bytes it runs, because they are this node's fact: a later host
/// ships others, and the reference then moves to them without a registration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PluginActivation {
    /// The settings a registration gave the plugin, with the code they run with.
    Generation {
        /// The registration that gave them and wrote this reference.
        registration: RegistrationId,
        /// Content address of the factory code it runs with, when the generation follows the
        /// host; absent when it runs what a registered source directory was built into.
        factory: Option<ContentHash>,
    },
    /// A host's factory code, run as itself with empty settings.
    Factory {
        /// Content address of the embedded component.
        artifact: ContentHash,
        /// The registration that chose it; absent when no registration did, as when mechanical
        /// recovery reached it.
        registration: Option<RegistrationId>,
    },
}

impl PluginActivation {
    /// The plugin's code it names.
    pub fn code(self) -> PluginCode {
        match self {
            Self::Generation {
                registration,
                factory,
            } => PluginCode::Generation {
                registration,
                factory,
            },
            Self::Factory { artifact, .. } => PluginCode::Factory { artifact },
        }
    }

    /// The registration that wrote it; absent only for factory code reached by recovery.
    pub fn registration(self) -> Option<RegistrationId> {
        match self {
            Self::Generation { registration, .. } => Some(registration),
            Self::Factory { registration, .. } => registration,
        }
    }

    /// The same reference on the factory code of another host; absent when it runs what a
    /// registered source directory was built into, which no host changes.
    ///
    /// Only the bytes change: the registration that wrote it, and with it the settings it runs
    /// with, stay.
    pub fn on_factory(self, artifact: ContentHash) -> Option<Self> {
        match self {
            Self::Generation {
                registration,
                factory: Some(_),
            } => Some(Self::Generation {
                registration,
                factory: Some(artifact),
            }),
            Self::Generation { factory: None, .. } => None,
            Self::Factory { registration, .. } => Some(Self::Factory {
                artifact,
                registration,
            }),
        }
    }
}
