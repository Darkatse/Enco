//! A history answer as `self_history` returns it: the registrations, then the comparison asked
//! for.
//!
//! The document and the JSON hold the same facts, and beside a comparison what to do next.
use super::{actions, code, fence, next, offered, path, step};
use crate::{
    clock::local_time,
    development::{
        Comparison, ComparisonMode, ContentFailure, ContentUnavailable, EntryError, FileDifference,
        HISTORY_PAGE_SIZE, History, HistoryPoint, UnitDiff,
    },
    status::{CallStep, Step, Steps},
};
use enco_core::{PLUGINS_DIRECTORY, PROFILES_DIRECTORY, RegistrationRef, Tz};
use enco_kernel::RegistrationDetails;
use serde::{Serialize, Serializer};

impl History {
    /// The history as the Markdown document a tool result shows.
    pub fn document(&self) -> String {
        let timezone = self.timezone;
        let Some(comparison) = &self.comparison else {
            let mut out = format!(
                "# Registration history\n\nNewest first, {HISTORY_PAGE_SIZE} per page. Times are in {timezone}.\n\n"
            );
            out.push_str(&entries(&self.registrations, timezone));
            if let Some(before) = &self.before {
                out.push_str(&format!(
                    "\nMore: {}.\n",
                    step(&Step::Call(CallStep::List(Some(before.clone()))))
                ));
            }
            return out;
        };
        let mut out = if let Some(entry) = self.registrations.first() {
            let mut out = format!(
                "# Registration {}\n\n{}\n\nTimes are in {timezone}.\n\n",
                entry.id,
                provenance(entry, timezone)
            );
            out.push_str(&actions::changes(&entry.changes, true));
            out.push_str(&format!(
                "\n## Diff from {}\n\n",
                point(comparison.from.as_ref())
            ));
            out
        } else {
            comparison_intro(comparison)
        };
        for (directory, error) in [
            (PLUGINS_DIRECTORY, &comparison.plugins_unreadable),
            (PROFILES_DIRECTORY, &comparison.profiles_unreadable),
        ] {
            if let Some(error) = error {
                out.push_str(&format!(
                    "\n### {}\n\nNot available: {}: {}.\n",
                    code(directory),
                    point(Some(&HistoryPoint::Home)),
                    unreadable(error)
                ));
            }
        }
        for unit in &comparison.units {
            if let Some(reason) = &unit.unavailable {
                out.push_str(&format!(
                    "\n### {}\n\nNot available: {}.\n",
                    whose(path(&unit.path), unit),
                    unavailable(reason)
                ));
            }
            for file in &unit.files {
                out.push_str(&format!("\n### {}\n\n", whose(code(&file.path), unit)));
                match &file.change {
                    FileDifference::Text { diff } => {
                        let fence = fence(diff, 3);
                        out.push_str(&format!("{fence}diff\n{diff}{fence}\n"));
                    }
                    FileDifference::AddedEmpty => out.push_str("Added an empty file.\n"),
                    FileDifference::RemovedEmpty => out.push_str("Removed an empty file.\n"),
                    FileDifference::Binary => out.push_str("Binary files differ.\n"),
                }
            }
        }
        out
    }
}

impl Serialize for History {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Answer<'a> {
            registrations: &'a [RegistrationDetails],
            before: &'a Option<RegistrationRef>,
            comparison: Option<Compared<'a>>,
            timezone: Tz,
        }
        #[derive(Serialize)]
        struct Compared<'a> {
            from: &'a Option<HistoryPoint>,
            to: &'a HistoryPoint,
            mode: ComparisonMode,
            units: &'a [UnitDiff],
            plugins_unreadable: &'a Option<EntryError>,
            profiles_unreadable: &'a Option<EntryError>,
            next: Option<Steps>,
        }
        // Both values are taken apart in full, so a field added to either is decided here too.
        let Self {
            registrations,
            before,
            comparison,
            timezone,
        } = self;
        let comparison = comparison.as_ref().map(|comparison| {
            let Comparison {
                from,
                to,
                mode,
                units,
                plugins_unreadable,
                profiles_unreadable,
                rewinds: _,
                can_register: _,
            } = comparison;
            Compared {
                from,
                to,
                mode: *mode,
                units,
                plugins_unreadable,
                profiles_unreadable,
                next: comparison.next(),
            }
        });
        Answer {
            registrations,
            before,
            comparison,
            timezone: *timezone,
        }
        .serialize(serializer)
    }
}

/// `path`, which is in `unit`; it says so where another plugin has taken the name.
fn whose(path: String, unit: &UnitDiff) -> String {
    if unit.name_taken {
        format!("{path} of another plugin")
    } else {
        path
    }
}

fn comparison_intro(comparison: &Comparison) -> String {
    let unregistered = comparison.mode == ComparisonMode::HomeChanges;
    let title = if unregistered {
        "Unregistered changes".into()
    } else {
        format!(
            "{} → {}",
            point(comparison.from.as_ref()),
            point(Some(&comparison.to))
        )
    };
    let mut out = format!("# {title}\n\n");
    let available: Vec<_> = comparison
        .units
        .iter()
        .filter(|unit| unit.unavailable.is_none())
        .map(|unit| whose(path(&unit.path), unit))
        .collect();
    let unlisted = usize::from(comparison.plugins_unreadable.is_some())
        + usize::from(comparison.profiles_unreadable.is_some());
    if comparison.units.is_empty() && unlisted == 0 {
        out.push_str("The file values match.\n");
        return out;
    }
    if !available.is_empty() {
        let noun = if available.len() == 1 {
            "path differs"
        } else {
            "paths differ"
        };
        out.push_str(&format!(
            "{} {noun}: {}.\n",
            available.len(),
            available.join(", ")
        ));
    }
    let unavailable = comparison.units.len() - available.len() + unlisted;
    if unavailable != 0 {
        let noun = if unavailable == 1 {
            "path cannot"
        } else {
            "paths cannot"
        };
        out.push_str(&format!("{unavailable} {noun} be compared.\n"));
    }
    let with_home =
        comparison.from == Some(HistoryPoint::Home) || comparison.to == HistoryPoint::Home;
    let taken = comparison.units.iter().filter(|unit| unit.name_taken);
    let taken: Vec<_> = taken.map(|unit| path(&unit.path)).collect();
    if with_home && !taken.is_empty() {
        out.push_str(&format!(
            "\nA rewind cannot write back the plugins removed from these paths until the ones there now are renamed: {}.\n",
            taken.join(", ")
        ));
    }
    if let Some(steps) = comparison.next() {
        out.push_str(&format!("\n{}\n", next(&steps)));
    }
    out
}

pub(super) fn entries(entries: &[RegistrationDetails], timezone: Tz) -> String {
    let mut out = String::new();
    for entry in entries {
        out.push_str(&format!(
            "- **registration {}** · {}\n",
            entry.id,
            provenance(entry, timezone)
        ));
        for line in actions::changes(&entry.changes, false).lines() {
            out.push_str(&format!("  {line}\n"));
        }
    }
    out
}

fn provenance(entry: &RegistrationDetails, timezone: Tz) -> String {
    format!(
        "{} · {}",
        local_time(entry.created_at, timezone),
        offered(&entry.initiator, &entry.node)
    )
}

pub(super) fn point(point: Option<&HistoryPoint>) -> String {
    match point {
        None => "before the first registration".into(),
        Some(HistoryPoint::Home) => "home".into(),
        Some(HistoryPoint::Registered) => "what is registered".into(),
        Some(HistoryPoint::Registration(id)) => format!("registration {id}"),
    }
}

pub(super) fn unavailable(failure: &ContentUnavailable) -> String {
    let cause = content_failure(&failure.cause);
    format!("{}: {cause}", point(Some(&failure.point)))
}

/// Why content could not be read, as the clause that follows what it is the content of.
pub(super) fn content_failure(cause: &ContentFailure) -> String {
    match cause {
        ContentFailure::Missing { hash, unreached } => match &unreached[..] {
            [] => format!("the stored content {} is missing", code(&hash.to_string())),
            nodes => {
                let nodes: Vec<_> = nodes.iter().map(|node| code(node)).collect();
                format!(
                    "this node does not hold the stored content, and no answer came from {}",
                    nodes.join(", ")
                )
            }
        },
        ContentFailure::Corrupt { reason } => format!("the stored content is corrupt: {reason}"),
        ContentFailure::Unreadable(error) => unreadable(error),
    }
}

/// An entry of the home that cannot be read, as the cause of what is not available.
fn unreadable(error: &EntryError) -> String {
    format!("{} {}", super::location(&error.path), error.problem)
}
