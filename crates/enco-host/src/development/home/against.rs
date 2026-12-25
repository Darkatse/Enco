//! What a Space unit in the home is judged against: this node's baseline of it and the latest
//! registration.
//!
//! The baseline is what the home last took from or gave to the Space's registrations. It tells
//! whose a difference between the home and the latest registration is, and every reader of the
//! home asks that here: the judgement of a unit, home following and the protection of a rewind.
use super::{HomeState, Meaning, missing_configuration};
use crate::{
    development::{Development, EntryError, HostFault},
    store::{BaselineEntry, HomeBaselines},
};
use enco_core::{ContentHash, IntentPath, PluginName, RegisteredText};
use enco_kernel::{RegisteredIntent, StoreError};
use std::{collections::BTreeSet, path::Path};

/// Which of the three the home's content of a unit, or of one file of a directory, is.
///
/// Content that is absent is compared as any other: what the home lacks is the latest
/// registration's when that holds none of it either.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::development) enum Held {
    /// What the latest registration holds: nothing to follow, and nothing to register.
    Latest,
    /// What the baseline holds, which the latest registration moved on from: no draft, and the
    /// home has yet to follow.
    Baseline,
    /// Neither: a draft of this node.
    Draft,
}

impl Held {
    /// Which of `baseline` and `latest` the content `home` is.
    pub(in crate::development) fn of<T: PartialEq>(
        home: Option<T>,
        baseline: Option<T>,
        latest: Option<T>,
    ) -> Self {
        if home == latest {
            Self::Latest
        } else if home == baseline {
            Self::Baseline
        } else {
            Self::Draft
        }
    }
}

/// This node's baseline of each of the Space's units, beside what the latest registration holds
/// of it.
pub(in crate::development) struct Against<'a> {
    baseline: HomeBaselines,
    latest: HomeBaselines,
    intent: &'a RegisteredIntent,
}

impl<'a> Against<'a> {
    /// The `baseline` of a home beside `intent`, the latest registered.
    pub(in crate::development) fn new(
        baseline: HomeBaselines,
        intent: &'a RegisteredIntent,
    ) -> Self {
        Self {
            baseline,
            latest: registered(intent),
            intent,
        }
    }

    /// The latest registered intent.
    pub(in crate::development) fn intent(&self) -> &'a RegisteredIntent {
        self.intent
    }

    /// The address the baseline holds of the unit at `path`.
    pub(in crate::development) fn baseline(&self, path: &IntentPath) -> Option<ContentHash> {
        self.baseline.get(path).map(|entry| entry.content)
    }

    /// The address the latest registration holds of the unit at `path`.
    pub(in crate::development) fn latest(&self, path: &IntentPath) -> Option<ContentHash> {
        self.latest.get(path).map(|entry| entry.content)
    }

    /// What the baseline of the unit at `path` becomes once the home holds what the latest
    /// registration holds of it; none removes it.
    pub(in crate::development) fn followed(&self, path: &IntentPath) -> Option<BaselineEntry> {
        self.latest.get(path).copied()
    }

    /// What the latest registration holds of every unit, which a unit's baseline becomes once
    /// the home holds it.
    pub(in crate::development) fn into_followed(self) -> HomeBaselines {
        self.latest
    }

    /// Whether the baseline of the unit at `path` already is what [`Against::followed`] gives.
    pub(in crate::development) fn is_followed(&self, path: &IntentPath) -> bool {
        self.baseline.get(path) == self.latest.get(path)
    }

    /// Every unit the baseline or the latest registration holds.
    pub(in crate::development) fn units(&self) -> BTreeSet<&IntentPath> {
        self.baseline.keys().chain(self.latest.keys()).collect()
    }

    /// The name of every plugin directory the latest registration holds.
    pub(in crate::development) fn directories(&self) -> impl Iterator<Item = &PluginName> {
        self.latest.keys().filter_map(|path| match path {
            IntentPath::Plugin(name) => Some(name),
            IntentPath::Configuration | IntentPath::Instructions(_) | IntentPath::Node(_) => None,
        })
    }

    /// Which of the three the unit at `path` is, where the home holds it at `home` or lacks
    /// it.
    pub(in crate::development) fn held(
        &self,
        path: &IntentPath,
        home: Option<ContentHash>,
    ) -> Held {
        Held::of(home, self.baseline(path), self.latest(path))
    }

    /// The state of the unit at `path`, which the home holds at `home` or lacks, and which is
    /// `held` of the three.
    ///
    /// None when neither the home nor the latest registration holds it. `meaning` is asked only
    /// of a draft both the home and the latest registration hold.
    pub(in crate::development) fn state(
        &self,
        path: &IntentPath,
        home: Option<ContentHash>,
        held: Held,
        meaning: impl FnOnce() -> Meaning,
    ) -> Result<Option<HomeState>, HostFault> {
        match home {
            Some(home) => self.present(path, home, held, meaning).map(Some),
            None => Ok(match held {
                Held::Latest => None,
                Held::Baseline => Some(HomeState::Behind { failed: None }),
                Held::Draft => Some(self.draft(path, HomeState::Removed)?),
            }),
        }
    }

    /// As [`Against::state`], for a unit the home holds at `home`.
    pub(in crate::development) fn present(
        &self,
        path: &IntentPath,
        home: ContentHash,
        held: Held,
        meaning: impl FnOnce() -> Meaning,
    ) -> Result<HomeState, HostFault> {
        Ok(match held {
            Held::Latest => HomeState::Registered,
            Held::Baseline => HomeState::Behind { failed: None },
            Held::Draft => {
                self.draft(path, HomeState::present(home, self.latest(path), meaning))?
            }
        })
    }

    /// As [`Against::state`], for a unit that is one file, whose address says which of the
    /// three it is.
    pub(in crate::development) fn file(
        &self,
        path: &IntentPath,
        home: Option<ContentHash>,
        meaning: impl FnOnce() -> Meaning,
    ) -> Result<Option<HomeState>, HostFault> {
        self.state(path, home, self.held(path, home), meaning)
    }

    /// The state of a draft of the unit at `path` that stands as `state` against the latest
    /// registration.
    ///
    /// It conflicts when the latest registration is no longer the baseline: another
    /// registration changed the unit since the home last followed it.
    fn draft(&self, path: &IntentPath, state: HomeState) -> Result<HomeState, HostFault> {
        if self.baseline(path) == self.latest(path) {
            return Ok(state);
        }
        // A baseline is of some registration, whatever names it is under by now, and each
        // registration that changes a unit names it.
        let changed_by = self.intent.changed_by(path).cloned().ok_or_else(|| {
            HostFault::Corrupt(format!(
                "{path} differs from this node's baseline, yet no accepted registration names it"
            ))
        })?;
        Ok(HomeState::Conflicted { changed_by })
    }

    /// Why a home at `root` without `config.toml` cannot be registered; none while it has yet
    /// to follow its first one.
    ///
    /// No registration removes `config.toml`, so only a home that never followed it lacks it
    /// without a fault.
    pub(in crate::development) fn missing_configuration(&self, root: &Path) -> Option<EntryError> {
        let awaited = self.held(&IntentPath::Configuration, None) == Held::Baseline;
        (!awaited).then(|| missing_configuration(root))
    }
}

/// What `intent` holds of each of the Space's units, in the form of the baseline of a home that
/// holds exactly that.
pub(in crate::development) fn registered(intent: &RegisteredIntent) -> HomeBaselines {
    let file = |content| BaselineEntry {
        content,
        plugin: None,
    };
    let configuration = intent.configuration();
    let configuration =
        configuration.map(|held| (IntentPath::Configuration, file(held.content.source)));
    let plugins = intent.plugins.iter().filter_map(|(name, plugin)| {
        let entry = BaselineEntry {
            content: plugin.directory()?.tree,
            plugin: Some(plugin.id),
        };
        Some((IntentPath::Plugin(name.clone()), entry))
    });
    let instructions = intent.instructions.iter().map(|(name, held)| {
        let path = IntentPath::Instructions(name.clone());
        (path, file(instructions_address(&held.content)))
    });
    configuration
        .into_iter()
        .chain(plugins)
        .chain(instructions)
        .collect()
}

/// The address of a file of standing instructions that holds `text`.
pub(in crate::development) fn instructions_address(text: &RegisteredText) -> ContentHash {
    ContentHash::of(text.as_str().as_bytes())
}

impl Development {
    /// This node's baseline beside `intent`, the latest registered.
    pub(in crate::development) async fn against<'a>(
        &self,
        intent: &'a RegisteredIntent,
    ) -> Result<Against<'a>, StoreError> {
        Ok(Against::new(self.store.home_baselines().await?, intent))
    }
}
