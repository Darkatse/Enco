//! The documents that registering, applying and rewinding return.
use super::{code, errors::unfollowed, health, location, next, path, quoted, tries_again};
use crate::{
    development::{Applied, HistoryPoint, HistoryQuery, Rewound},
    status::{CallStep, Steps},
};
use enco_core::{Health, IntentPath};
use enco_kernel::{
    InstructionsChangeKind, NodeConfigurationChange, NodeRegistered, PluginChangeKind, Registered,
    TRIAL_CALLS, UnitChange,
};
use std::collections::BTreeMap;

/// A registration as the Markdown document a tool result shows.
pub fn registration_document(registered: &Registered) -> String {
    let mut out = registration_facts(registered);
    out.push_str(&recheck());
    out
}

fn recheck() -> String {
    format!(
        "\n{}\n",
        next(&Steps::sequence(vec![CallStep::Recheck.into()]))
    )
}

fn registration_facts(registered: &Registered) -> String {
    let mut out = format!("# Registration {}\n\n", registered.registration.id);
    if let Some(reason) = registered.registration.initiator.reason() {
        out.push_str(&format!("{}\n\n", quoted(reason.as_str())));
    }
    out.push_str(&changes(&registered.changes, true));
    if !registered.probes.is_empty() {
        out.push_str("\nChecks:\n");
        for probe in &registered.probes {
            out.push_str(&format!(
                "- {} answered a real call through {}.\n",
                code(&probe.user),
                code(&format!(
                    "[{}.{}]",
                    enco_kernel::ENDPOINT_TABLE.name(),
                    probe.endpoint
                ))
            ));
        }
    }
    if let Some(reason) = &registered.unfollowed {
        out.push_str(&format!(
            "\nThis node does not run this registration yet. {} {}\n",
            unfollowed(reason),
            tries_again()
        ));
    }
    for warning in &registered.warnings {
        out.push_str(&format!("\nCleanup warning: {warning}\n"));
    }
    out
}

/// A registration of the node's own intent, under its own heading.
fn node_registration_facts(registered: &NodeRegistered) -> String {
    let mut out = format!(
        "# Registration {}\n\nOf this node's own paths, which no other node holds.\n\n",
        registered.registration
    );
    if let Some(reason) = registered.initiator.reason() {
        out.push_str(&format!("{}\n\n", quoted(reason.as_str())));
    }
    out.push_str(&changes(&registered.changes, true));
    if let Some(reason) = &registered.unpublished {
        out.push_str(&format!(
            "\nEnco does not run with this registration yet: {reason}. It does from the next time it publishes what it runs, at the latest when it restarts.\n"
        ));
    }
    out
}

impl Applied {
    /// The apply as the Markdown document a tool result shows: each scope's registration under
    /// its own heading, the node's own first.
    pub fn document(&self) -> String {
        let registrations: Vec<_> = self
            .node
            .as_ref()
            .map(node_registration_facts)
            .into_iter()
            .chain(self.registered.as_ref().map(registration_facts))
            .collect();
        let mut out = if registrations.is_empty() {
            "# Nothing registered\n\nNothing in the home would change what is registered.\n".into()
        } else {
            registrations.join("\n")
        };
        if let Some(reason) = &self.unfollowed {
            out.push_str(&format!(
                "\nThis node does not run the latest registration yet. {} {}\n",
                unfollowed(reason),
                tries_again()
            ));
        }
        if !self.text_only.is_empty() {
            out.push_str(&format!("\nText-only changes in {} stay in the home until those paths next change code or configuration.\n", self.text_only.iter().map(path).collect::<Vec<_>>().join(", ")));
        }
        if !self.builds.is_empty() {
            out.push_str("\nBuilds:\n");
            for build in &self.builds {
                let outcome = match (build.reused, build.code_changed) {
                    (true, true) => "reused a retained build",
                    (false, true) => "built",
                    (true, false) => "reused a retained build; the code is unchanged",
                    (false, false) => "built; the code is unchanged",
                };
                out.push_str(&format!(
                    "- {}: {outcome}.",
                    path(&IntentPath::Plugin(build.name.clone()))
                ));
                if let Some(log) = &build.log {
                    out.push_str(&format!(
                        " Full log: {} (retained until the build directory is cleaned).",
                        location(log)
                    ));
                }
                out.push('\n');
                for diagnostic in &build.diagnostics {
                    out.push_str(&format!("  - {diagnostic}\n"));
                }
            }
        }
        if let Some(registered) = &self.registered {
            let on_trial = registered.changes.iter().any(|change| match change {
                UnitChange::Plugin { change, .. } => change
                    .selected()
                    .is_some_and(|selected| selected.health == Some(Health::Trial)),
                UnitChange::Configuration { .. }
                | UnitChange::Instructions { .. }
                | UnitChange::NodeConfiguration { .. }
                | UnitChange::NodeInstructions { .. } => false,
            });
            if on_trial {
                out.push_str(&format!(
                    "\nNew code and settings start on trial: each becomes healthy after its probe and {TRIAL_CALLS} successful calls while it runs; one that fails first is rolled back to what ran before.\n"
                ));
            }
        }
        if self.node.is_some() || self.registered.is_some() {
            out.push_str(&recheck());
        }
        out
    }
}

impl Rewound {
    /// The rewind as the Markdown document a tool result shows.
    pub fn document(&self) -> String {
        let registration = &self.registration;
        if self.written.is_empty() && self.removed.is_empty() {
            let facts = if self.unchanged.is_empty() {
                format!("No path's registered version changed after registration {registration}.")
            } else {
                format!(
                    "These paths already hold registration {registration}'s version: {}.",
                    self.unchanged
                        .iter()
                        .map(path)
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            };
            return format!(
                "# Rewound to registration {registration}\n\nNothing was written. {facts}\n"
            );
        }
        let mut out = format!(
            "# Rewound to registration {registration}\n\nThese paths now hold registration {registration}'s version. Nothing is registered yet.\n\n"
        );
        for (label, paths) in [
            ("Written", &self.written),
            ("Removed", &self.removed),
            ("Already matching", &self.unchanged),
        ] {
            for target in paths {
                out.push_str(&format!("- {label}: {}\n", path(target)));
            }
        }
        let steps = Steps::sequence(vec![
            CallStep::Review(HistoryQuery::Compare {
                from: None,
                to: HistoryPoint::Home,
            })
            .into(),
            CallStep::Register.into(),
        ]);
        out.push_str(&format!("\n{}\n", next(&steps)));
        out
    }
}

pub(super) fn changes(changes: &[UnitChange], failures: bool) -> String {
    let mut groups: BTreeMap<IntentPath, Vec<&UnitChange>> = BTreeMap::new();
    for change in changes {
        groups.entry(change.path()).or_default().push(change);
    }
    let mut out = String::new();
    for (target, changes) in groups {
        let created = changes.iter().any(|change| {
            matches!(
                change,
                UnitChange::Plugin {
                    change: PluginChangeKind::Created,
                    ..
                }
            )
        });
        let mut details = Vec::new();
        for change in changes {
            match change {
                UnitChange::Configuration { sections }
                | UnitChange::NodeConfiguration {
                    change: NodeConfigurationChange::Sections(sections),
                } => {
                    let tables = sections
                        .iter()
                        .map(|table| code(&format!("[{table}]")))
                        .collect::<Vec<_>>()
                        .join(", ");
                    details.push(format!("changed {tables}"));
                }
                UnitChange::NodeConfiguration {
                    change: NodeConfigurationChange::Removed,
                } => details.push("removed".into()),
                UnitChange::Plugin {
                    change: PluginChangeKind::Created,
                    ..
                } => {}
                UnitChange::Plugin { change, .. } => {
                    details.push(plugin_change(change, created, failures))
                }
                UnitChange::Instructions { change, .. }
                | UnitChange::NodeInstructions { change } => details.push(
                    match change {
                        InstructionsChangeKind::Text => "new text",
                        InstructionsChangeKind::Removed => "removed",
                    }
                    .into(),
                ),
            }
        }
        if details.is_empty() && created {
            details.push("created".into());
        }
        out.push_str(&format!("- {}: {}\n", path(&target), details.join("; ")));
    }
    out
}

fn plugin_change(change: &PluginChangeKind, created: bool, failures: bool) -> String {
    let mut detail = match change {
        PluginChangeKind::Created => "created".into(),
        PluginChangeKind::Renamed { from } => format!("renamed from {}", code(from)),
        PluginChangeKind::Removed => "removed".into(),
        PluginChangeKind::Code { .. } => if created {
            "created with new code"
        } else {
            "new code"
        }
        .into(),
        PluginChangeKind::Factory { .. } => if created {
            "created with factory code"
        } else {
            "factory code"
        }
        .into(),
        PluginChangeKind::Settings { .. } => "new settings".into(),
    };
    // The registration is this one, so the code needs no number; factory code is never on trial.
    if let Some(selected) = change.selected()
        && let Some(standing) = &selected.health
    {
        let state = match standing {
            Health::Trial if !selected.active => "retired during trial",
            standing => health(standing),
        };
        detail.push_str(&format!(" · {state}"));
        if failures && let Some(failure) = standing.failure() {
            detail.push_str(&format!(": {}", failure.message));
        }
    }
    detail
}
