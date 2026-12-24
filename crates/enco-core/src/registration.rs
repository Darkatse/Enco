//! Accepted changes to the Space's intent, each recorded whole.
use crate::{
    CallId, Configuration, ContentHash, DateTime, InstructionsChanges, NodeId, PluginId,
    PluginName, PluginSettings, Reason, RegistrationId, SessionRef, Utc,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// One accepted change to the Space's intent, which every node records as it is.
///
/// It says what it changes and nothing that follows from it. What it leaves registered beside
/// that, such as the code new settings run with, is what the registrations before it left.
///
/// Standing instructions are text, which nothing builds or tries, so the registration is their
/// only record.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Registration {
    /// Structural commit order, independent of wall clocks.
    pub id: RegistrationId,
    /// The node that prepared the change and offered it to the Space.
    pub node: NodeId,
    /// Caller responsible for this accepted change.
    pub initiator: Initiator,
    /// What it does to each plugin it changes.
    pub plugins: BTreeMap<PluginId, PluginChange>,
    /// The configuration it registers, in place of the one before; none leaves that registered.
    pub configuration: Option<Configuration>,
    /// The standing instructions it changes.
    pub instructions: InstructionsChanges,
    /// Observation time for display.
    pub created_at: DateTime<Utc>,
}

impl Registration {
    /// Whether it changes nothing.
    pub fn is_empty(&self) -> bool {
        self.plugins.is_empty() && self.configuration.is_none() && self.instructions.is_empty()
    }

    /// The source directories it chooses, which name all the content its plugins bring.
    pub fn directories(&self) -> impl Iterator<Item = &SourceDirectory> {
        let choices = self.plugins.values().filter_map(PluginChange::code);
        choices.filter_map(CodeChoice::directory)
    }
}

/// What a registration does to one plugin.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PluginChange {
    /// It names a plugin that had no name, and gives it code and settings.
    Created {
        /// Directory and routing name.
        name: PluginName,
        /// The code it chooses.
        code: CodeChoice,
        /// The settings the code runs with.
        settings: PluginSettings,
    },
    /// It chooses code for a named plugin, and gives the settings the code runs with.
    Code {
        /// The code it chooses.
        code: CodeChoice,
        /// The settings the code runs with.
        settings: PluginSettings,
    },
    /// It gives new settings to the code an earlier registration chose.
    Settings {
        /// The settings that code runs with from now on.
        settings: PluginSettings,
    },
    /// It gives the plugin another name, and leaves its code and settings.
    Renamed {
        /// Directory and routing name from now on.
        name: PluginName,
    },
    /// It removes the plugin and releases its name.
    Removed,
}

impl PluginChange {
    /// The name the plugin has from now on, when the change writes it: none inside where it
    /// removes the plugin.
    pub fn name(&self) -> Option<Option<&PluginName>> {
        match self {
            Self::Created { name, .. } | Self::Renamed { name } => Some(Some(name)),
            Self::Removed => Some(None),
            Self::Code { .. } | Self::Settings { .. } => None,
        }
    }

    /// The code it chooses; none when it keeps the earlier choice.
    pub fn code(&self) -> Option<&CodeChoice> {
        match self {
            Self::Created { code, .. } | Self::Code { code, .. } => Some(code),
            Self::Settings { .. } | Self::Renamed { .. } | Self::Removed => None,
        }
    }

    /// The settings it gives the plugin; none when it leaves those it has.
    pub fn settings(&self) -> Option<&PluginSettings> {
        match self {
            Self::Created { settings, .. }
            | Self::Code { settings, .. }
            | Self::Settings { settings } => Some(settings),
            Self::Renamed { .. } | Self::Removed => None,
        }
    }
}

/// What a registration does to a unit that is one file.
///
/// A unit the registration leaves as it was is not in the registration at all, so there is no
/// case for that here.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileChange<T> {
    /// It gives the unit this content, the first or in place of another.
    Content(T),
    /// It removes the unit.
    Removed,
}

impl<T> FileChange<T> {
    /// The change that leaves the unit holding `content`; none removes the unit.
    pub fn leaving(content: Option<T>) -> Self {
        content.map_or(Self::Removed, Self::Content)
    }

    /// The same change, borrowing its content.
    pub fn as_ref(&self) -> FileChange<&T> {
        match self {
            Self::Content(content) => FileChange::Content(content),
            Self::Removed => FileChange::Removed,
        }
    }

    /// What the unit holds from now on; none where the change removes it.
    pub fn content(&self) -> Option<&T> {
        match self {
            Self::Content(content) => Some(content),
            Self::Removed => None,
        }
    }
}

/// The code a registration chooses for a plugin.
///
/// It is intent, the same on every node: only a source directory names component bytes. Factory
/// code each node takes from its own host.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CodeChoice {
    /// A source directory, and the component bytes it was built into.
    Directory(SourceDirectory),
    /// The host's factory code, which the plugin follows from host to host.
    Factory,
}

impl CodeChoice {
    /// The source directory it names; none for factory code.
    pub fn directory(&self) -> Option<&SourceDirectory> {
        match self {
            Self::Directory(directory) => Some(directory),
            Self::Factory => None,
        }
    }
}

/// A plugin's source directory as it was built: its files, and the component bytes they gave.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SourceDirectory {
    /// Content address of its files, as the manifest that lists them.
    pub tree: ContentHash,
    /// Content address of the SDK it was built with, as the host that built it gives it.
    pub sdk: ContentHash,
    /// Content address of the component bytes it was built into.
    pub artifact: ContentHash,
}

/// Provenance of an accepted change; Agent reasoning remains in its Session log.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Initiator {
    /// An explicit owner command.
    Owner {
        /// The owner's explanation, if any.
        reason: Option<Reason>,
    },
    /// The host: the initial registration, or naming the factory plugins a later host ships.
    Host,
    /// A tool call made by an Agent.
    Agent {
        /// Session containing the reasoning and tool invocation, with the name it had then.
        ///
        /// The Session is held by one node, so the record carries the name: a node that does
        /// not hold the Session has nowhere to look it up.
        session: SessionRef,
        /// Invocation which requested registration.
        call: CallId,
        /// Explanation given before changing registered behavior.
        reason: Reason,
    },
}

impl Initiator {
    /// The caller's explanation; host changes have no caller-provided reason.
    pub fn reason(&self) -> Option<&Reason> {
        match self {
            Self::Owner { reason } => reason.as_ref(),
            Self::Agent { reason, .. } => Some(reason),
            Self::Host => None,
        }
    }

    /// The tool call that asked for the change; none when no Agent did.
    pub fn call(&self) -> Option<CallId> {
        match self {
            Self::Agent { call, .. } => Some(*call),
            Self::Owner { .. } | Self::Host => None,
        }
    }
}
