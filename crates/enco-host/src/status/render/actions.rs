//! The documents that registering, applying and rewinding return.
use super::{code, errors::not_run, health, location, next, path, quoted, tries_again};
use crate::{
    development::{Applied, Rewound, SpaceResult},
    status::{CallStep, Steps},
};
use enco_core::{CodeChoice, Health, IntentPath, NodeName, RegistrationRef};
use enco_kernel::{
    FileChangeKind, NodeRegistered, PluginChangeKind, Registered, TRIAL_CALLS, UnitChange,
};

/// A registration as the Markdown document a tool result shows.
///
/// `node` names this node when whoever reads it is on another.
pub fn registration_document(registered: &Registered, node: Option<&NodeName>) -> String {
    let mut out = registration_facts(registered);
    out.push_str(&recheck(node));
    out
}

/// What a call that was cut off had registered, as its result says it.
///
/// Whoever reads it is on this node: of a call that another node ran, that node alone can tell.
pub(crate) fn interrupted_document(registered: &[RegistrationRef]) -> String {
    let registered: Vec<_> = registered
        .iter()
        .map(|registration| format!("registration {registration}"))
        .collect();
    format!(
        "The result of this call was not recorded. The call made {}.\n{}",
        registered.join(" and "),
        recheck(None)
    )
}

/// To check again; `node` names this node when whoever reads it is on another.
fn recheck(node: Option<&NodeName>) -> String {
    format!(
        "\n{}\n",
        next(&Steps::sequence(vec![CallStep::Recheck.into()]), node)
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
            not_run(reason),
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
    ///
    /// `node` names this node when whoever reads it is on another.
    pub fn document(&self, node: Option<&NodeName>) -> String {
        let registrations: Vec<_> = self
            .node
            .as_ref()
            .map(node_registration_facts)
            .into_iter()
            .chain(self.space.registered().map(registration_facts))
            .collect();
        let mut out = if registrations.is_empty() {
            "# Nothing registered\n\nNothing in the home would change what is registered.\n".into()
        } else {
            registrations.join("\n")
        };
        if let SpaceResult::Unchanged {
            unfollowed: Some(reason),
        } = &self.space
        {
            out.push_str(&format!(
                "\nThis node does not run the latest registration yet. {} {}\n",
                not_run(reason),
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
        if let Some(registered) = self.space.registered() {
            let on_trial = registered.changes.iter().any(|change| match change {
                UnitChange::Plugin { change, .. } => change
                    .here()
                    .is_some_and(|here| here.health == Some(Health::Trial)),
                UnitChange::File { .. } => false,
            });
            if on_trial {
                out.push_str(&format!(
                    "\nNew code and settings start on trial: each becomes healthy after its probe and {TRIAL_CALLS} successful calls while it runs; one that fails first is rolled back to what ran before.\n"
                ));
            }
        }
        if self.node.is_some() || self.space.registered().is_some() {
            out.push_str(&recheck(node));
        }
        out
    }
}

impl Rewound {
    /// The rewind as the Markdown document a tool result shows.
    ///
    /// `node` names this node when whoever reads it is on another.
    pub fn document(&self, node: Option<&NodeName>) -> String {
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
        let steps = Steps::sequence(vec![CallStep::Review.into(), CallStep::Register.into()]);
        out.push_str(&format!("\n{}\n", next(&steps, node)));
        out
    }
}

/// One line for each change, in the order of the paths they are at.
///
/// `failures` says why code that failed did.
pub(super) fn changes(changes: &[UnitChange], failures: bool) -> String {
    let mut lines: Vec<_> = changes
        .iter()
        .map(|change| (change.path(), unit_change(change, failures)))
        .collect();
    lines.sort();
    lines
        .into_iter()
        .map(|(target, detail)| format!("- {}: {detail}\n", path(&target)))
        .collect()
}

fn unit_change(change: &UnitChange, failures: bool) -> String {
    match change {
        UnitChange::Plugin { change, .. } => plugin_change(change, failures),
        UnitChange::File { change, .. } => file_change(change),
    }
}

fn file_change(change: &FileChangeKind) -> String {
    match change {
        FileChangeKind::Configuration { sections } => {
            let tables: Vec<_> = sections
                .iter()
                .map(|table| code(&format!("[{table}]")))
                .collect();
            format!("changed {}", tables.join(", "))
        }
        FileChangeKind::Text => "new text".into(),
        FileChangeKind::Removed => "removed".into(),
    }
}

fn plugin_change(change: &PluginChangeKind, failures: bool) -> String {
    let chosen = |code: &CodeChoice| match code {
        CodeChoice::Directory(_) => "new code",
        CodeChoice::Factory => "factory code",
    };
    let mut detail = match change {
        PluginChangeKind::Created { code, .. } => format!("created with {}", chosen(code)),
        PluginChangeKind::Code { code, .. } => chosen(code).into(),
        PluginChangeKind::Settings { .. } => "new settings".into(),
        PluginChangeKind::Renamed { from } => format!("renamed from {}", code(from)),
        PluginChangeKind::Removed => "removed".into(),
    };
    // The registration is this one, so the code needs no number; factory code is never on trial.
    if let Some(here) = change.here()
        && let Some(tried) = &here.health
    {
        let state = match tried {
            Health::Trial if !here.active => "retired during trial",
            tried => health(tried),
        };
        detail.push_str(&format!(" · {state}"));
        if failures && let Some(failure) = tried.failure() {
            detail.push_str(&format!(": {}", failure.message));
        }
    }
    detail
}
