//! Listing registrations, and comparing the files of two registrations or of one and the home.
//!
//! A comparison stays within the scopes both of its sides hold: a registration holds the units
//! of its own scope, and the home and what is registered now hold those of both. Comparisons
//! read registered intent with the same queries registration uses.
use super::{Development, DevelopmentError, Failed, Operation, RewindArguments, until_cancelled};
mod content;
mod diff;
mod query;
use crate::status::{CallStep, Step, Steps};
pub use content::{ContentFailure, ContentUnavailable};
use content::{Side, Unit};
use diff::compare_contents;
use enco_core::*;
use enco_kernel::{RegisteredIntent, RegisteredNodeIntent, RegistrationDetails, Registry};
pub use query::{HISTORY_PAGE_SIZE, HistoryPoint, HistoryQuery};
use serde::Serialize;
use std::collections::BTreeMap;
use tokio_util::sync::CancellationToken;

/// The answer to a history request.
#[derive(Serialize)]
pub struct History {
    /// A page of registrations, newest first, or the registration compared with the one before it.
    pub registrations: Vec<RegistrationDetails>,
    /// The cursor for older registrations, when more exist.
    pub before: Option<RegistrationRef>,
    /// The comparison, when one was asked for.
    pub comparison: Option<Comparison>,
    /// The owner's time zone, in which registration times are shown.
    pub timezone: Tz,
}

/// How the files of two sides differ, and what to do about it.
#[derive(Serialize)]
pub struct Comparison {
    /// The side the comparison starts from; absent only before the first registration.
    pub from: Option<HistoryPoint>,
    /// The side the comparison ends at.
    pub to: HistoryPoint,
    /// Which pair of sides this is, which decides the suggested steps.
    pub mode: ComparisonMode,
    /// One entry for each unit that differs: `config.toml`, a plugin directory, a file of
    /// standing instructions, or a unit of the node's own intent.
    pub units: Vec<UnitDiff>,
    /// Directories that two plugins would both need, so no rewind can write them.
    pub conflicting_paths: Vec<IntentPath>,
    /// What to do about the differences, if anything.
    ///
    /// Actions include only paths addressable by the rewind tool.
    pub next: Option<Steps>,
}

/// Which pair of sides a comparison has.
#[derive(Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ComparisonMode {
    /// What is registered against the home: the edits not yet registered.
    HomeChanges,
    /// The home against a registration: what a rewind to that registration would write.
    RewindPreview,
    /// Any other pair, such as two registrations.
    Registrations,
}

/// How one unit differs between the two sides: `config.toml`, a plugin directory or a file of
/// standing instructions.
#[derive(Serialize)]
pub struct UnitDiff {
    /// Where the unit is in the home.
    pub path: IntentPath,
    /// The plugin's identity, which stays the same across renames; absent for a unit that is one
    /// file and for a directory no registration has.
    pub plugin: Option<PluginId>,
    /// The files that differ; empty when one side cannot be read.
    pub files: Vec<FileDiff>,
    /// Why one side cannot be read, if it cannot.
    pub unavailable: Option<ContentUnavailable>,
}

/// One file that differs.
#[derive(Serialize)]
pub struct FileDiff {
    /// The file's path in the home, such as `config.toml` or `plugins/web/src/lib.rs`.
    pub path: String,
    /// How it differs.
    #[serde(flatten)]
    pub change: FileDifference,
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

/// How one scope's units differ between the two sides of a comparison.
struct Compared {
    units: BTreeMap<Unit, UnitDiff>,
    /// The registration a rewind would write these units back to, with the paths it can
    /// address: present when one side is the home and the other a registration.
    rewind: Option<(RegistrationRef, Vec<IntentPath>)>,
    /// Directories that two plugins would both need.
    conflicting: Vec<IntentPath>,
}

/// The two sides of a comparison within one scope, each as `within` reads it there; none when a
/// side holds no unit of the scope.
///
/// Without a side to start from, the comparison starts before the scope's first registration.
fn sides<R>(
    from: Option<&HistoryPoint>,
    to: &HistoryPoint,
    within: impl Fn(&HistoryPoint) -> Option<Side<R>>,
) -> Option<(Side<R>, Side<R>)> {
    let from = match from {
        Some(from) => within(from)?,
        None => Side::Nothing,
    };
    Some((from, within(to)?))
}

/// The registration a rewind between the two sides writes the home back to: the pair is the
/// home and one registration.
fn rewind_target<R: Clone>(from: &Side<R>, to: &Side<R>) -> Option<R> {
    match (from, to) {
        (Side::Home, Side::Registration(registration))
        | (Side::Registration(registration), Side::Home) => Some(registration.clone()),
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
    ) -> Result<History, Failed> {
        until_cancelled(cancel, self.read_history(registry, query))
            .await
            .map_err(|error| Operation::History.failed(error))
    }

    async fn read_history(
        &self,
        registry: &Registry,
        query: HistoryQuery,
    ) -> Result<History, DevelopmentError> {
        let timezone = registry.view().config.kernel.timezone;
        let (from, to) = match query {
            HistoryQuery::List { before } => {
                let mut registrations = registry
                    .history(before.as_ref(), HISTORY_PAGE_SIZE + 1)
                    .await?;
                let more = registrations.len() > HISTORY_PAGE_SIZE;
                registrations.truncate(HISTORY_PAGE_SIZE);
                return Ok(History {
                    before: more
                        .then(|| registrations.last().map(|entry| entry.id.clone()))
                        .flatten(),
                    registrations,
                    comparison: None,
                    timezone,
                });
            }
            HistoryQuery::Compare { from, to } => (from, to),
        };
        let mut registrations = Vec::new();
        let from = match (from, &to) {
            (Some(from), _) => Some(from),
            (None, HistoryPoint::Registration(id)) => {
                let detail = registry.registration(id).await?;
                let from = detail.previous.clone().map(HistoryPoint::Registration);
                registrations.push(detail);
                from
            }
            (None, HistoryPoint::Home | HistoryPoint::Registered) => Some(HistoryPoint::Registered),
        };
        let comparison = self.comparison(registry, from, to).await?;
        Ok(History {
            registrations,
            before: None,
            comparison: Some(comparison),
            timezone,
        })
    }

    /// Compare the two sides in each scope both hold; `from` is absent before the first
    /// registration of the scope `to` is in.
    async fn comparison(
        &self,
        registry: &Registry,
        from: Option<HistoryPoint>,
        to: HistoryPoint,
    ) -> Result<Comparison, DevelopmentError> {
        let latest = registry.registered_intent(None).await?;
        let latest_id = latest.accepted()?.id;
        let node_latest = registry.node_intent(None).await?;
        let space = sides(from.as_ref(), &to, |point| point.in_space(latest_id));
        let node = sides(from.as_ref(), &to, |point| {
            point.in_node(node_latest.registration.as_ref())
        });
        let mut compared = Vec::new();
        if let Some((from, to)) = space {
            compared.push(self.space_comparison(registry, from, to, &latest).await?);
        }
        if let Some((from, to)) = node {
            let comparison = self.node_comparison(registry, from, to, &node_latest);
            compared.push(comparison.await?);
        }
        match (compared.is_empty(), from) {
            // Each side holds some scope, so two that share none are registrations of
            // different scopes.
            (true, Some(from)) => Err(DevelopmentError::ComparedScopes { from, to }),
            (_, from) => Ok(Comparison::of(from, to, compared)),
        }
    }

    /// How the Space's units differ between two sides; `latest` is what is registered now.
    async fn space_comparison(
        &self,
        registry: &Registry,
        from: Side<RegistrationId>,
        to: Side<RegistrationId>,
        latest: &RegisteredIntent,
    ) -> Result<Compared, DevelopmentError> {
        // A plugin is shown under the name it has at the side the comparison ends at; the home
        // holds the latest names.
        let names = match (&from, &to) {
            (Side::Home, _) | (_, Side::Home | Side::Nothing) => latest.clone(),
            (_, Side::Registration(id)) => registry.registered_intent(Some(*id)).await?,
        };
        let before = self.contents(registry, &from, &names).await?;
        let after = self.contents(registry, &to, &names).await?;
        let units = compare_contents(before, after);
        let (rewind, conflicting) = match rewind_target(&from, &to) {
            Some(id) => {
                let target = registry.registered_intent(Some(id)).await?;
                let (paths, conflicting) = rewind_paths(&units, latest, &target);
                (
                    (!paths.is_empty()).then_some((id.into(), paths)),
                    conflicting,
                )
            }
            None => (None, Vec::new()),
        };
        Ok(Compared {
            units,
            rewind,
            conflicting,
        })
    }

    /// How the units of the node's own intent differ between two sides; `latest` is what the
    /// node registers now.
    async fn node_comparison(
        &self,
        registry: &Registry,
        from: Side<NodeRegistrationRef>,
        to: Side<NodeRegistrationRef>,
        latest: &RegisteredNodeIntent,
    ) -> Result<Compared, DevelopmentError> {
        let before = self.node_contents(registry, &from).await?;
        let after = self.node_contents(registry, &to).await?;
        let units = compare_contents(before, after);
        let rewind = match rewind_target(&from, &to) {
            Some(registration) => {
                let target = registry.node_intent(Some(&registration)).await?;
                // A rewind addresses a unit while either registration holds it.
                let paths: Vec<_> = units
                    .values()
                    .filter(|diff| diff.unavailable.is_none())
                    .map(|diff| diff.path.clone())
                    .filter(|path| {
                        latest
                            .rewind_units(&target, Some(std::slice::from_ref(path)))
                            .is_ok()
                    })
                    .collect();
                (!paths.is_empty()).then_some((registration.into(), paths))
            }
            None => None,
        };
        Ok(Compared {
            units,
            rewind,
            conflicting: Vec::new(),
        })
    }
}

impl Comparison {
    /// The comparison of `from` and `to`, put together from each scope both sides hold.
    fn of(from: Option<HistoryPoint>, to: HistoryPoint, compared: Vec<Compared>) -> Self {
        // The home's unregistered changes are those of every scope, which a registration of the
        // home takes together.
        let mode = if (&from, &to) == (&Some(HistoryPoint::Registered), &HistoryPoint::Home) {
            ComparisonMode::HomeChanges
        } else if from == Some(HistoryPoint::Home) {
            ComparisonMode::RewindPreview
        } else {
            ComparisonMode::Registrations
        };
        let readable = compared
            .iter()
            .flat_map(|scope| scope.units.values())
            .any(|diff| diff.unavailable.is_none());
        let mut units = Vec::new();
        let mut rewinds = Vec::new();
        let mut conflicting_paths = Vec::new();
        for scope in compared {
            units.extend(scope.units.into_values());
            rewinds.extend(scope.rewind);
            conflicting_paths.extend(scope.conflicting);
        }
        // Each scope is rewound by a call of its own, to a registration of that scope.
        let rewind = |purpose: fn(RewindArguments) -> CallStep| {
            let steps: Vec<Step> = rewinds
                .iter()
                .cloned()
                .map(|(registration, paths)| {
                    purpose(RewindArguments {
                        registration,
                        paths: Some(paths),
                    })
                    .into()
                })
                .collect();
            (!steps.is_empty()).then_some(steps)
        };
        let next = match mode {
            ComparisonMode::HomeChanges if readable => Some(Steps {
                first: vec![CallStep::Register.into()],
                alternative: rewind(CallStep::Discard),
            }),
            _ => rewind(CallStep::Rewind).map(Steps::sequence),
        };
        Self {
            from,
            to,
            mode,
            units,
            conflicting_paths,
            next,
        }
    }
}

/// The paths a rewind to the target addresses, as decided by the one rewind scope, and the
/// directories that two plugins would need at once.
fn rewind_paths(
    compared: &BTreeMap<Unit, UnitDiff>,
    latest: &RegisteredIntent,
    target: &RegisteredIntent,
) -> (Vec<IntentPath>, Vec<IntentPath>) {
    let scope = latest.rewind_scope(target);
    let available = compared
        .iter()
        .filter(|(_, diff)| diff.unavailable.is_none());
    let plugins: Vec<_> = available
        .clone()
        .filter_map(|(unit, _)| match unit {
            Unit::Plugin(id) => Some(*id),
            Unit::Configuration | Unit::Unregistered(_) | Unit::Instructions(_) | Unit::Node(_) => {
                None
            }
        })
        .collect();
    let collisions = scope.collisions(plugins.iter().copied());
    let mut paths: Vec<_> = available
        .filter_map(|(unit, _)| match unit {
            Unit::Configuration => Some(IntentPath::Configuration),
            Unit::Instructions(file) if scope.holds(file) => {
                Some(IntentPath::Instructions(file.clone()))
            }
            Unit::Instructions(_) | Unit::Plugin(_) | Unit::Unregistered(_) | Unit::Node(_) => None,
        })
        .collect();
    paths.extend(
        plugins
            .iter()
            .filter_map(|id| scope.addressable(*id))
            .filter(|directory| !collisions.contains(*directory))
            .cloned()
            .map(IntentPath::Plugin),
    );
    let conflicting = collisions.into_iter().map(IntentPath::Plugin).collect();
    (paths, conflicting)
}
