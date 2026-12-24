//! Listing registrations, and comparing the files of two registrations or of one and the home.
//!
//! A comparison stays within the scopes both of its sides hold: a registration holds the units
//! of its own scope, and the home and what is registered now hold those of both. Comparisons
//! read registered intent with the same queries registration uses.
//!
//! An answer carries only facts; `status` writes its document, its JSON and what to do next.
use super::{
    CommonError, Development, EntryError, Failed, directories::Directories, home::Home,
    scope::RegisteredScope, until_cancelled,
};
mod content;
mod diff;
mod query;
pub use content::{ContentFailure, ContentUnavailable};
use content::{LoadedSide, Side, Unit, contents};
use enco_core::*;
use enco_kernel::{RegistrationDetails, Registry, RegistryError};
pub use query::{HISTORY_PAGE_SIZE, HistoryPoint, HistoryQuery};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use tokio::sync::OnceCell;
use tokio_util::sync::CancellationToken;

/// The answer to a history request, by what was asked for.
#[derive(Serialize)]
#[serde(untagged)]
pub enum History {
    /// A page of the registrations of both scopes.
    Page {
        /// The registrations, newest first.
        registrations: Vec<RegistrationDetails>,
        /// The cursor for older ones, when more exist.
        before: Option<RegistrationRef>,
        /// The owner's time zone, in which registration times are shown.
        timezone: Tz,
    },
    /// One registration, and how it differs from the one before it.
    Registration {
        /// The one asked for, with what it changed.
        registration: Box<RegistrationDetails>,
        /// Its files compared with those of the registration before it.
        comparison: Comparison,
        /// The owner's time zone, in which registration times are shown.
        timezone: Tz,
    },
    /// How two sides differ.
    Comparison {
        /// The comparison of the two.
        comparison: Comparison,
    },
}

/// Why reading the history failed.
#[derive(Debug)]
pub enum HistoryFailure {
    /// The two sides to compare are registrations of different scopes, which hold no unit in
    /// common.
    DifferentScopes {
        /// The side the comparison was to start from.
        from: HistoryPoint,
        /// The side it was to end at.
        to: HistoryPoint,
    },
    /// What any operation may meet.
    Common(CommonError),
}

impl HistoryFailure {
    pub(super) fn code(&self) -> &'static str {
        match self {
            Self::DifferentScopes { .. } => code::TOOL_INVALID_ARGUMENTS,
            Self::Common(error) => error.code(),
        }
    }
}

impl<E: Into<CommonError>> From<E> for HistoryFailure {
    fn from(error: E) -> Self {
        Self::Common(error.into())
    }
}

/// How the files of two sides differ, and what a rewind of them can address.
pub struct Comparison {
    /// The side the comparison starts from; absent only before the first registration.
    pub from: Option<HistoryPoint>,
    /// The side the comparison ends at.
    pub to: HistoryPoint,
    /// One entry for each unit that differs, in the order of their paths.
    ///
    /// A unit is `config.toml`, a plugin directory, a file of standing instructions, or a unit
    /// of the node's own intent.
    pub units: Vec<UnitDiff>,
    /// Why `plugins` in the home cannot be listed; plugin directories were then not compared.
    pub plugins_unreadable: Option<EntryError>,
    /// Why `profiles` in the home cannot be listed; profile instructions were then not compared.
    pub profiles_unreadable: Option<EntryError>,
    /// Each scope's target registration and addressable paths for rewinding this comparison.
    pub(crate) rewinds: Vec<(RegistrationRef, Vec<IntentPath>)>,
    /// Whether an apply would register one of `units`, where they are the home's unregistered
    /// changes; false for any other comparison.
    ///
    /// It would when no entry of the home stands in its way and one of them is a draft it
    /// registers.
    pub(crate) can_register: bool,
}

/// How one unit differs between the two sides.
#[derive(Serialize)]
pub struct UnitDiff {
    /// Where the unit is in the home.
    pub path: IntentPath,
    /// The plugin's identity, which stays the same across renames; absent for a unit that is one
    /// file and for a directory no registration has.
    pub plugin: Option<PluginId>,
    /// Whether another plugin has taken the name in `path`; that one may differ too, in a unit
    /// of its own.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub name_taken: bool,
    /// What differs in it; its case is a key of its own in JSON.
    #[serde(flatten)]
    pub difference: UnitDifference,
}

/// What a comparison finds in a unit whose two sides are not equal.
#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UnitDifference {
    /// The files that differ.
    Files(Vec<FileDiff>),
    /// One side cannot be read, so its files are not compared.
    Unavailable(ContentUnavailable),
}

/// One file that differs.
#[derive(Serialize)]
pub struct FileDiff {
    /// The file's path in the home, such as `config.toml` or `plugins/web/src/lib.rs`.
    pub path: String,
    /// How it differs.
    #[serde(flatten)]
    pub difference: FileDifference,
}

/// How a file differs between the two sides.
#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FileDifference {
    /// The file is text on both sides.
    Text {
        /// The change as a unified diff.
        diff: String,
    },
    /// An empty file was added.
    AddedEmpty,
    /// An empty file was removed.
    RemovedEmpty,
    /// One side is not text, so the change is not shown line by line.
    Binary,
}

/// Whether a comparison of `from` with `to` shows the home's unregistered changes.
fn shows_unregistered_changes(from: Option<&HistoryPoint>, to: &HistoryPoint) -> bool {
    from == Some(&HistoryPoint::Registered) && *to == HistoryPoint::Home
}

/// How one scope's units differ between the two sides of a comparison.
struct Compared {
    units: BTreeMap<Unit, UnitDiff>,
    /// The registration a rewind would write these units back to, with the paths it can
    /// address: present when one side is the home and the other a registration.
    rewind: Option<(RegistrationRef, Vec<IntentPath>)>,
    /// Why `plugins` in the home cannot be listed; only the Space scope holds plugin directories.
    plugins_unreadable: Option<EntryError>,
    /// Why `profiles` in the home cannot be listed; only the Space scope holds profile files.
    profiles_unreadable: Option<EntryError>,
}

/// The two sides of a comparison within one scope, each as `within` reads it there; none when a
/// side holds no unit of the scope.
///
/// Without a side to start from, the comparison starts before the scope's first registration.
fn sides(
    from: Option<&HistoryPoint>,
    to: &HistoryPoint,
    within: impl Fn(&HistoryPoint) -> Option<Side>,
) -> Option<(Side, Side)> {
    let from = match from {
        Some(from) => within(from)?,
        None => Side::Nothing,
    };
    Some((from, within(to)?))
}

/// The plugin directories of both sides; a node's own intent has none.
///
/// Where one side is the home they are by the names of `latest`, which the home holds and a
/// rewind writes to; else by those of the side the comparison ends at.
fn plugin_directories(from: &LoadedSide, to: &LoadedSide, latest: &RegisteredScope) -> Directories {
    let naming = match (from, to) {
        (LoadedSide::Home(_), _) | (_, LoadedSide::Home(_) | LoadedSide::Nothing) => latest,
        (_, LoadedSide::Registration { registered, .. }) => registered,
    };
    let other = match (from, to) {
        (LoadedSide::Registration { registered, .. }, _)
        | (_, LoadedSide::Registration { registered, .. }) => registered,
        _ => latest,
    };
    match (naming, other) {
        (RegisteredScope::Space(naming), RegisteredScope::Space(other)) => {
            Directories::named_by(naming, other)
        }
        _ => Directories::default(),
    }
}

/// The registration a rewind between the two sides writes the home back to: the pair is the
/// home and one registration.
fn rewind_target<'b, 'a>(
    from: &'b LoadedSide<'a>,
    to: &'b LoadedSide<'a>,
) -> Option<(&'b RegistrationRef, &'b RegisteredScope)> {
    match (from, to) {
        (
            LoadedSide::Home(_),
            LoadedSide::Registration {
                registration,
                registered,
            },
        )
        | (
            LoadedSide::Registration {
                registration,
                registered,
            },
            LoadedSide::Home(_),
        ) => Some((registration, registered.as_ref())),
        _ => None,
    }
}

impl Development {
    /// Compare file values by plugin identity; names only locate their current paths.
    ///
    /// Nothing in the home changes. Cancelled, it ends at once, also while it waits for the
    /// files of a registration that another node holds.
    pub async fn history(
        &self,
        registry: &Registry,
        query: HistoryQuery,
        cancel: &CancellationToken,
    ) -> Result<History, Box<Failed>> {
        let read = until_cancelled(cancel, self.read_history(registry, query)).await;
        read.unwrap_or_else(|cancelled| Err(cancelled.into()))
            .map_err(|cause| Box::new(Failed::History(cause)))
    }

    async fn read_history(
        &self,
        registry: &Registry,
        query: HistoryQuery,
    ) -> Result<History, HistoryFailure> {
        let timezone = registry.view().config.kernel.timezone;
        let (from, to) = match query {
            HistoryQuery::List { before } => {
                let mut registrations = registry
                    .history(before.as_ref(), HISTORY_PAGE_SIZE + 1)
                    .await?;
                let more = registrations.len() > HISTORY_PAGE_SIZE;
                registrations.truncate(HISTORY_PAGE_SIZE);
                return Ok(History::Page {
                    before: more
                        .then(|| registrations.last().map(|entry| entry.id.clone()))
                        .flatten(),
                    registrations,
                    timezone,
                });
            }
            HistoryQuery::Compare { from, to } => (from, to),
        };
        let from = match (from, &to) {
            (Some(from), _) => from,
            (None, HistoryPoint::Registration(id)) => {
                let registration = registry.registration(id).await?;
                let from = registration
                    .previous
                    .clone()
                    .map(HistoryPoint::Registration);
                return Ok(History::Registration {
                    comparison: self.comparison(registry, from, to).await?,
                    registration: Box::new(registration),
                    timezone,
                });
            }
            (None, HistoryPoint::Home | HistoryPoint::Registered) => HistoryPoint::Registered,
        };
        let comparison = self.comparison(registry, Some(from), to).await?;
        Ok(History::Comparison { comparison })
    }

    /// Compare the two sides in each scope both hold; `from` is absent before the first
    /// registration of the scope `to` is in.
    async fn comparison(
        &self,
        registry: &Registry,
        from: Option<HistoryPoint>,
        to: HistoryPoint,
    ) -> Result<Comparison, HistoryFailure> {
        let scopes = [
            RegisteredScope::latest(registry, Scope::Space).await?,
            RegisteredScope::latest(registry, Scope::Node).await?,
        ];
        // The home is read once, by the first side that is the home, for every scope alike.
        let home = OnceCell::new();
        let mut compared = Vec::new();
        for latest in &scopes {
            let latest_id = latest.registration()?;
            if let Some((from, to)) = sides(from.as_ref(), &to, |point| {
                point.in_scope(latest.scope(), latest_id.as_ref())
            }) {
                let comparison = self.scope_comparison(registry, from, to, latest, &home);
                compared.push(comparison.await?);
            }
        }
        let from = match (compared.is_empty(), from) {
            // Each side holds some scope, so two that share none are registrations of
            // different scopes.
            (true, Some(from)) => return Err(HistoryFailure::DifferentScopes { from, to }),
            (_, from) => from,
        };
        // Where no unit differs there is nothing to register.
        let differs = compared.iter().any(|scope| !scope.units.is_empty());
        let can_register = match home.get() {
            Some(home) if differs && shows_unregistered_changes(from.as_ref(), &to) => {
                self.can_register(home, &scopes).await?
            }
            _ => false,
        };
        Ok(Comparison::of(from, to, compared, can_register))
    }

    /// How one scope's units differ between two sides; `latest` is what the scope registers now.
    async fn scope_comparison(
        &self,
        registry: &Registry,
        from: Side,
        to: Side,
        latest: &RegisteredScope,
        home: &OnceCell<Home>,
    ) -> Result<Compared, HistoryFailure> {
        let before_side = self.load_side(registry, from, latest, home).await?;
        let after_side = self.load_side(registry, to, latest, home).await?;
        let directories = plugin_directories(&before_side, &after_side, latest);
        let mut before = contents(&before_side, latest.scope(), &directories)?;
        let mut after = contents(&after_side, latest.scope(), &directories)?;
        // The home was read when a side is the home; only Space holds plugin and profile dirs.
        let (plugins_unreadable, profiles_unreadable) = match (latest.scope(), home.get()) {
            (Scope::Space, Some(home)) => {
                before.leave_out_unlisted(home);
                after.leave_out_unlisted(home);
                (
                    home.plugins.as_ref().err().cloned(),
                    home.instructions.unlisted.clone(),
                )
            }
            _ => (None, None),
        };
        let rewind = rewind_target(&before_side, &after_side);
        if let Some((registration, target)) = rewind {
            let registered = match before_side {
                LoadedSide::Home(_) => &mut after,
                _ => &mut before,
            };
            self.show_as_rewound(registered, registration, target, latest)
                .await?;
        }
        let units = self.compare_contents(before, after).await?;
        let rewind = match rewind {
            Some((registration, target)) => {
                let paths = latest.rewind_paths(target, &units)?;
                (!paths.is_empty()).then_some((registration.clone(), paths))
            }
            None => None,
        };
        Ok(Compared {
            units,
            rewind,
            plugins_unreadable,
            profiles_unreadable,
        })
    }
}

impl Comparison {
    /// Whether it shows the home's unregistered changes: what is registered against the home.
    pub fn shows_unregistered_changes(&self) -> bool {
        shows_unregistered_changes(self.from.as_ref(), &self.to)
    }

    /// The comparison of `from` and `to`, put together from each scope both sides hold;
    /// `can_register` is as the field says.
    fn of(
        from: Option<HistoryPoint>,
        to: HistoryPoint,
        compared: Vec<Compared>,
        can_register: bool,
    ) -> Self {
        let mut units = Vec::new();
        let mut rewinds = Vec::new();
        let mut plugins_unreadable = None;
        let mut profiles_unreadable = None;
        for scope in compared {
            units.extend(scope.units.into_values());
            rewinds.extend(scope.rewind);
            plugins_unreadable = plugins_unreadable.or(scope.plugins_unreadable);
            profiles_unreadable = profiles_unreadable.or(scope.profiles_unreadable);
        }
        units.sort_by(|one: &UnitDiff, other| one.path.cmp(&other.path));
        Self {
            from,
            to,
            units,
            plugins_unreadable,
            profiles_unreadable,
            rewinds,
            can_register,
        }
    }
}

impl RegisteredScope {
    /// The paths to offer a rewind from `self` to `target` among `compared`, in order.
    fn rewind_paths(
        &self,
        target: &Self,
        compared: &BTreeMap<Unit, UnitDiff>,
    ) -> Result<Vec<IntentPath>, RegistryError> {
        let (latest, target) = (self.files()?, target.files()?);
        let taken = compared.keys().filter_map(|unit| match unit {
            Unit::NameTaken(name, _) => Some(name),
            Unit::File(_) | Unit::Plugin(..) | Unit::Unregistered(_) => None,
        });
        let taken: BTreeSet<_> = taken.collect();
        let offered = compared.iter().filter(|(unit, diff)| {
            let written = match unit {
                // One that the home alone holds is not offered: a rewind would delete it.
                Unit::File(path) => latest.contains_key(path) || target.contains_key(path),
                // Where two plugins had the path, it would rewind the one that has the name now.
                Unit::Plugin(name, _) => !taken.contains(name),
                Unit::NameTaken(..) | Unit::Unregistered(_) => false,
            };
            written && matches!(diff.difference, UnitDifference::Files(_))
        });
        let mut offered: Vec<_> = offered.map(|(unit, _)| unit.path()).collect();
        offered.sort();
        Ok(offered)
    }
}
