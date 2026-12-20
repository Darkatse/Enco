//! How a unit in the home stands against what is registered, decided once without building.
//!
//! Filesystem reading lives in `read`. This module defines [`HomeState`], the judgement that
//! status, registration, rename inference and history read. A unit differs from what is
//! registered by [`HomeState::present`]; for the Space's units `against` adds this node's
//! baseline, which tells a draft from a registration the home has yet to follow, and `judge`
//! judges each kind of them. The node alone registers its own units, which are judged in `node`.
mod against;
mod judge;
mod read;

use super::{
    Development, DevelopmentError, EntryError, FollowFailure, cache, scope::RegisteredScope, tree,
};
pub(super) use against::{Against, Held, registered};
use enco_core::{ContentHash, InstructionsFile, IntentPath, PluginName, PluginSettings};
use enco_kernel::{ChangedBy, RegisteredIntent};
pub(super) use judge::{drafted, judge_configuration, judge_instructions};
pub(super) use read::{Home, HomeEntry, HomeFile, SpaceUnits, missing_configuration, read_entry};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;

/// The state of one unit in the home against what is registered.
///
/// Byte equality and meaning are distinct facts; judging the home never builds source and never
/// fetches content from other nodes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum HomeState {
    /// No draft: the home holds what is registered.
    Registered,
    /// No draft: the home holds what an earlier registration left, and has yet to follow the
    /// latest.
    Behind {
        /// Why home following could not write the latest registration's content here, when its
        /// last pass could not.
        #[serde(skip_serializing_if = "Option::is_none")]
        failed: Option<FollowFailure>,
    },
    /// Draft: a new file or directory in the home, with nothing registered there.
    Added,
    /// Draft: both the home and the registration hold content, and their bytes differ.
    Modified {
        /// Whether what registration takes from the unit differs too.
        meaning: Meaning,
    },
    /// Draft: the registered file or source directory is absent from the home.
    Removed,
    /// Draft: the home holds an unregistered change of a unit that another registration
    /// changed since the home last followed it.
    Conflicted {
        /// Which accepted registration last changed the unit, and who offered it.
        #[serde(flatten)]
        changed_by: ChangedBy,
    },
    /// The entry in the home cannot be used as it is.
    Unusable(EntryError),
}

/// How a modified unit's meaning compares with what is registered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Meaning {
    /// The parsed document or retained build matches what is registered, so applying registers
    /// nothing for the unit.
    Same,
    /// What registration takes from the unit differs from what is registered.
    Different,
    /// No retained build with this host's SDK tells yet whether the built code differs.
    Unknown,
}

impl HomeState {
    /// The state of a unit the home holds, usable, as `home`, where a registration holds
    /// `registered` of it or nothing.
    ///
    /// The two are compared as they are given: by address, or by content whose bytes are its
    /// meaning. `meaning` is evaluated only when both exist and differ.
    pub(super) fn present<T: PartialEq>(
        home: T,
        registered: Option<T>,
        meaning: impl FnOnce() -> Meaning,
    ) -> Self {
        match registered {
            None => Self::Added,
            Some(registered) if home == registered => Self::Registered,
            Some(_) => Self::Modified { meaning: meaning() },
        }
    }

    /// Whether an apply has something to register for a unit in this state: its content, or
    /// its removal.
    ///
    /// A source whose built code is not known counts, since only building it tells.
    pub(super) fn is_registrable(&self) -> bool {
        match self {
            Self::Added
            | Self::Removed
            | Self::Modified {
                meaning: Meaning::Different | Meaning::Unknown,
            } => true,
            Self::Registered
            | Self::Behind { .. }
            | Self::Modified {
                meaning: Meaning::Same,
            }
            | Self::Conflicted { .. }
            | Self::Unusable(_) => false,
        }
    }

    /// Whether the unit's bytes changed while what registration takes from it did not: an apply
    /// registers nothing for it, and says so.
    pub(super) fn is_text_only(&self) -> bool {
        matches!(
            self,
            Self::Modified {
                meaning: Meaning::Same
            }
        )
    }
}

/// How a plugin's table in `config.toml` compares with the registered settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SettingsComparison {
    /// The table is the registered one.
    Same,
    /// The table differs from the registered one.
    Changed,
    /// `config.toml` or its plugin tables cannot be read; the reason is reported for `config.toml`.
    Unknown,
}

/// How a plugin in the home compares with what is registered.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct HomePlugin {
    /// Its source directory against the registered source; absent when neither holds one, or
    /// while `plugins` cannot be listed.
    pub code: Option<HomeState>,
    /// Its table in `config.toml` against the registered settings.
    pub settings: SettingsComparison,
}

/// The `[plugin.<name>]` tables of the home's `config.toml` and of the registered one, from
/// which any plugin's settings are compared.
///
/// A side is none while its tables cannot be read.
pub(super) struct PluginTables {
    home: Option<BTreeMap<PluginName, PluginSettings>>,
    registered: Option<BTreeMap<PluginName, PluginSettings>>,
}

impl PluginTables {
    fn of(read: &Home, latest: &RegisteredIntent) -> Self {
        // A plugin table this host cannot read is reported as an invalid table of `config.toml`,
        // so here it only makes the settings comparison unknown.
        let tables = |document| enco_kernel::plugin_settings(document).ok();
        let registered = match latest.configuration() {
            Some(config) => tables(&config.document),
            None => Some(BTreeMap::new()),
        };
        let home = HomeFile::usable(read.configuration.as_ref())
            .ok()
            .flatten()
            .and_then(|(_, document)| tables(document));
        Self { home, registered }
    }

    /// Compare one plugin's `[plugin.<name>]` table in `config.toml` with its registered one.
    pub(super) fn compare(&self, name: &PluginName) -> SettingsComparison {
        match (&self.home, &self.registered) {
            (Some(home), Some(registered)) if home.get(name) == registered.get(name) => {
                SettingsComparison::Same
            }
            (Some(_), Some(_)) => SettingsComparison::Changed,
            _ => SettingsComparison::Unknown,
        }
    }
}

/// Every unit of the Space's intent in the home, judged against this node's baseline and the
/// latest registration.
pub(super) struct JudgedSpace {
    pub configuration: HomeState,
    /// Why `plugins` cannot be listed; no plugin directory is judged then.
    pub plugins_unreadable: Option<EntryError>,
    /// Each source directory that the home holds or a registration does.
    pub plugins: BTreeMap<PluginName, HomeState>,
    pub settings: PluginTables,
    /// Why `profiles` cannot be listed; no profile's file is judged then.
    pub profiles_unreadable: Option<EntryError>,
    /// Each file of standing instructions that the home holds or a registration does.
    pub instructions: BTreeMap<InstructionsFile, HomeState>,
}

impl JudgedSpace {
    /// The state of every unit judged.
    fn states(&self) -> impl Iterator<Item = &HomeState> {
        std::iter::once(&self.configuration)
            .chain(self.plugins.values())
            .chain(self.instructions.values())
    }

    /// These states, where each unit that has yet to follow says why the last pass of home
    /// following could not write it, when `failures` holds that.
    ///
    /// Only the status reads the reason, so no judgement carries it.
    pub(super) fn with_failures(mut self, failures: &BTreeMap<IntentPath, FollowFailure>) -> Self {
        let configuration = std::iter::once((IntentPath::Configuration, &mut self.configuration));
        let plugins = self.plugins.iter_mut();
        let plugins = plugins.map(|(name, state)| (IntentPath::Plugin(name.clone()), state));
        let instructions = self.instructions.iter_mut();
        let instructions =
            instructions.map(|(file, state)| (IntentPath::Instructions(file.clone()), state));
        for (path, state) in configuration.chain(plugins).chain(instructions) {
            if let HomeState::Behind { failed } = state {
                *failed = failures.get(&path).cloned();
            }
        }
        self
    }
}

/// A configuration file as a judgement reads it: the address of its exact bytes, and its
/// document.
pub(super) type Configuration<'a> = (ContentHash, &'a Value);

/// Whether a configuration document whose bytes differ from `registered` still means the same
/// (as when only a comment changed).
pub(super) fn configuration_meaning(
    document: &Value,
    registered: Option<Configuration<'_>>,
) -> Meaning {
    if registered.is_some_and(|(_, registered)| registered == document) {
        Meaning::Same
    } else {
        Meaning::Different
    }
}
