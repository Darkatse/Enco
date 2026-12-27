//! A failure document says what the operation had done, why it failed, and what to do next.
use super::{code, history, location, next, path, sentence};
use crate::development::{
    ApplyFailure, BuildFailure, CommonError, Failed, HistoryFailure, RenameFailure, RewindFailure,
    ScaffoldFailure, TARGET, ToolchainProblem, tree::WriteConflict,
};
use enco_core::{IntentPath, NodeName, PluginName, Scope};
use enco_kernel::{Cause, NodeRegistered, RegistryError};
use std::path::PathBuf;

impl std::fmt::Display for Failed {
    /// The document as whoever is on this node reads it.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.document(None))
    }
}

impl std::error::Error for Failed {}

impl Failed {
    /// The failure as the document a tool result shows.
    ///
    /// `node` names this node when whoever reads it is on another.
    pub fn document(&self, node: Option<&NodeName>) -> String {
        let (done, why) = match self {
            Self::Apply { node, cause } => (self.registered(node.as_ref()), not_applied(cause)),
            Self::FirstStart(cause) => ("Enco did not start.".into(), not_applied(cause)),
            Self::Start(error) => ("Enco did not start.".into(), not_started(error)),
            Self::Rename { cause, .. } => (
                whether_registered(self.decision_unknown()).into(),
                not_renamed(cause),
            ),
            Self::Rewind { written, cause, .. } => (files(written), not_rewound(cause)),
            Self::Scaffold { written, cause } => (files(written), not_created(cause)),
            // Reading changes nothing.
            Self::History(cause) => (String::new(), not_read(cause)),
            Self::Status(error) => (String::new(), sentence(error)),
        };
        let mut out = done;
        if !out.is_empty() && !out.ends_with('\n') {
            out.push(' ');
        }
        out.push_str(&why);
        let next = next(&self.next(), node);
        if !next.is_empty() {
            out.push_str(&format!("\n{next}"));
        }
        out
    }

    /// What an apply had registered: `node`, of the node's own intent, and what is known of the
    /// Space's.
    fn registered(&self, node: Option<&NodeRegistered>) -> String {
        let unknown = self.decision_unknown();
        let Some(node) = node else {
            return whether_registered(unknown).into();
        };
        let own: Vec<_> = node
            .changes
            .iter()
            .map(|change| path(&change.path()))
            .collect();
        let shared = if unknown {
            "Whether the paths every node shares were registered is not known."
        } else {
            "The paths every node shares are not registered."
        };
        format!(
            "Registration {} of this node's own {} stands. {shared}",
            node.registration,
            own.join(" and ")
        )
    }
}

fn whether_registered(unknown: bool) -> &'static str {
    if unknown {
        "Whether this was registered is not known."
    } else {
        "Not registered."
    }
}

/// The file operations that were completed, `written` being the paths they changed.
fn files(written: &[PathBuf]) -> String {
    if written.is_empty() {
        return "Nothing was written.".into();
    }
    let written = written.iter().map(|path| format!("- {}\n", location(path)));
    format!(
        "Stopped before finishing. Completed file operations:\n{}",
        written.collect::<String>()
    )
}

fn not_applied(cause: &ApplyFailure) -> String {
    match cause {
        ApplyFailure::Unusable(entries) => {
            let entries = entries
                .iter()
                .map(|error| format!("\n- {}", sentence(error)));
            format!("These paths cannot be used:{}", entries.collect::<String>())
        }
        ApplyFailure::BuildsFailed(failures) => {
            let failures = failures.iter().map(|(name, failure)| {
                format!("\n- {}", build(&IntentPath::Plugin(name.clone()), failure))
            });
            format!(
                "These plugins did not build:{}",
                failures.collect::<String>()
            )
        }
        ApplyFailure::AmbiguousRename { missing, added, .. } => format!(
            "Registered {} {} missing while {} {} new, so registering cannot tell a rename from a removal and a new plugin.",
            paths(missing),
            if missing.len() == 1 { "is" } else { "are" },
            paths(added),
            if added.len() == 1 { "is" } else { "are" },
        ),
        ApplyFailure::Conflicted { conflicts, .. } => {
            let conflicts = conflicts.iter().map(|conflict| {
                let changed_by = &conflict.changed_by;
                format!(
                    "\n- {}: registration {}, {}",
                    path(&conflict.path),
                    changed_by.registration,
                    super::offered(&changed_by.initiator, &changed_by.node)
                )
            });
            format!(
                "These paths hold unregistered changes, and a later registration changed them as well:{}",
                conflicts.collect::<String>()
            )
        }
        ApplyFailure::Common(error) => sentence(error),
    }
}

fn not_started(error: &CommonError) -> String {
    match error {
        CommonError::Registry(reason) => not_run(reason),
        error => sentence(error),
    }
}

fn not_renamed(cause: &RenameFailure) -> String {
    match cause {
        RenameFailure::DirectoryExists(name) => directory_exists(name),
        RenameFailure::Factory(name) => {
            format!(
                "{} is a factory plugin, and those keep their names.",
                code(name)
            )
        }
        RenameFailure::Unavailable(cause) => format!(
            "The registered {} cannot be read: {}.",
            path(&IntentPath::Configuration),
            history::content_failure(cause)
        ),
        RenameFailure::Common(error) => sentence(error),
    }
}

fn not_rewound(cause: &RewindFailure) -> String {
    match cause {
        RewindFailure::OtherScope {
            path: target,
            registration,
        } => format!(
            "{} cannot be rewound to registration {registration}: {}.",
            path(target),
            match target.scope() {
                Scope::Node =>
                    "it is this node's own, and only the node's own registrations, written <node>:<number>, hold it",
                Scope::Space =>
                    "every node shares it, and only the registrations written as a plain number hold it",
            }
        ),
        RewindFailure::UnknownPath(target) => format!(
            "{} cannot be rewound: neither registration nor the home has it.",
            path(target)
        ),
        RewindFailure::NameTaken(target) => format!(
            "The plugin that was at {} was removed and cannot be written back: another plugin has its name now.",
            path(target)
        ),
        RewindFailure::Blocked { conflicts, .. } => {
            let entries = conflicts.iter().map(|blocked| list(&blocked.conflicts));
            format!(
                "These entries block the rewind:{}",
                entries.collect::<String>()
            )
        }
        RewindFailure::Unavailable {
            path: target,
            content,
        } => format!(
            "{} cannot be read from {}.",
            path(target),
            history::unavailable(content)
        ),
        RewindFailure::Common(error) => sentence(error),
    }
}

fn not_created(cause: &ScaffoldFailure) -> String {
    match cause {
        ScaffoldFailure::NameTaken(name) => {
            format!("{} is already registered or reserved.", code(name))
        }
        ScaffoldFailure::DirectoryExists(name) => directory_exists(name),
        ScaffoldFailure::Common(error) => sentence(error),
    }
}

fn not_read(cause: &HistoryFailure) -> String {
    match cause {
        HistoryFailure::DifferentScopes { from, to } => format!(
            "{} and {} cannot be compared: one registers the paths every node shares, the other this node's own.",
            history::point(Some(from)),
            history::point(Some(to))
        ),
        HistoryFailure::Common(error) => sentence(error),
    }
}

fn directory_exists(name: &PluginName) -> String {
    format!(
        "{} already exists.",
        path(&IntentPath::Plugin(name.clone()))
    )
}

fn build(target: &IntentPath, failure: &BuildFailure) -> String {
    match failure {
        BuildFailure::Unusable(error) => sentence(error),
        BuildFailure::Cargo {
            stage,
            diagnostics,
            log,
        } => format!(
            "{}: {} failed.\n{}\nFull log: {}\nLogs are retained until the build directory is cleaned.",
            path(target),
            code(&format!("cargo {stage}")),
            diagnostics.join("\n"),
            location(log)
        ),
        BuildFailure::NoArtifact(log) => format!(
            "{}: Cargo produced no component. Full log: {}\nLogs are retained until the build directory is cleaned.",
            path(target),
            location(log)
        ),
        BuildFailure::EmptySettings(error) => {
            format!("{} cannot load with empty settings: {error}.", path(target))
        }
        BuildFailure::TooLarge { bytes } => format!(
            "{} builds into a component of {bytes} bytes; a registered component holds at most {}.",
            path(target),
            crate::CONTENT_MAX_BYTES
        ),
        BuildFailure::SourceChanged => format!("{} changed while it was built.", path(target)),
        BuildFailure::Toolchain { channel, problem } => {
            let install = code(&format!(
                "rustup toolchain install {channel} --profile minimal --component clippy --target {TARGET}"
            ));
            match problem {
                ToolchainProblem::NotFound { program } => format!(
                    "{} builds with Rust {channel}, but the environment its build gets leads to no program {}.",
                    path(target),
                    code(program)
                ),
                ToolchainProblem::Fails { said } => format!(
                    "{} builds with Rust {channel}, and {} fails under it:\n{said}\nIf the toolchain is not installed, install it with {install}.",
                    path(target),
                    code("rustc")
                ),
                ToolchainProblem::Target => format!(
                    "{} builds with Rust {channel}, which lacks the {} target. Install it with {install}.",
                    path(target),
                    code(TARGET)
                ),
                ToolchainProblem::Release { found } => format!(
                    "{} builds with Rust {channel}, but the environment its build gets leads to a {} of release {found}, which does not go through rustup.",
                    path(target),
                    code("rustc")
                ),
            }
        }
    }
}

/// Why this node does not run what is registered, as a sentence.
///
/// What is registered stands, so what an operation is told as its rejection is said here of
/// what the node would run; every other reason reads as it does for an operation.
pub(super) fn not_run(reason: &RegistryError) -> String {
    match reason {
        RegistryError::Rejected(rejected) => format!(
            "What it would run does not pass this node's checks: {}.",
            Cause::joined(rejected)
        ),
        other => sentence(other),
    }
}

pub(super) fn list(conflicts: &[WriteConflict]) -> String {
    conflicts
        .iter()
        .map(|conflict| {
            let (entry, reason) = match conflict {
                WriteConflict::Unregistered { path } => (path, "has unregistered changes"),
                WriteConflict::Occupied { path } => {
                    (path, "is an ignored entry where a registered file belongs")
                }
                WriteConflict::Ignored { path } => (
                    path,
                    "is an ignored entry that keeps the directory from being removed",
                ),
                WriteConflict::IgnoreRulesChanged { path } => (
                    path,
                    "is ignored now and could become source under the restored ignore rules",
                ),
            };
            format!("\n- {} {reason}.", location(entry))
        })
        .collect()
}

fn paths(names: &[PluginName]) -> String {
    names
        .iter()
        .map(|name| path(&IntentPath::Plugin(name.clone())))
        .collect::<Vec<_>>()
        .join(", ")
}
