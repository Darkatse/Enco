//! A failure document says what the operation left behind, what failed, and what to do next.
use super::{causes, code, history, location, next, path};
use crate::development::{
    BuildFailure, DevelopmentError, Failed, Operation, RewindConflict, TARGET, ToolchainProblem,
    tree::WriteConflict,
};
use enco_core::{IntentPath, NodeUnit, Scope};
use enco_kernel::{RegistryError, Unobtained};
use std::path::PathBuf;

impl std::fmt::Display for Failed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&failure(self))
    }
}

impl std::error::Error for Failed {}

fn failure(failed: &Failed) -> String {
    let mut out = left_behind(&failed.operation, &failed.error);
    if !out.is_empty() {
        out.push(' ');
    }
    out.push_str(&facts(&failed.error));
    let next = next(&failed.next());
    if !next.is_empty() {
        out.push('\n');
        out.push_str(&next);
    }
    out
}

/// What the operation changed before it failed; reading changes nothing.
fn left_behind(operation: &Operation, error: &DevelopmentError) -> String {
    let completed = |written: &[PathBuf]| {
        let mut out = String::from("Completed file operations:");
        for path in written {
            out.push_str(&format!("\n- {}", location(path)));
        }
        out.push('\n');
        out
    };
    let registered = if error.is_undecided() {
        "Whether this was registered is not known: the control plane did not decide the change before the operation ended, and it may still take effect."
    } else {
        "Not registered."
    };
    match (operation, error) {
        (Operation::Apply, DevelopmentError::NodeStands { node, .. }) => {
            let own = node.changes.iter().map(|change| path(&change.path()));
            let shared = if error.is_undecided() {
                "Whether the paths every node shares were registered is not known: the control plane did not decide the change before the operation ended, and they may still take effect."
            } else {
                "The paths every node shares are not registered."
            };
            format!(
                "Registration {} of this node's own {} stands. {shared}",
                node.registration,
                own.collect::<Vec<_>>().join(" and ")
            )
        }
        (Operation::Rename { name, to }, DevelopmentError::Moved(_)) => format!(
            "{registered} The source moved from {} to {}.",
            path(&IntentPath::Plugin(name.clone())),
            path(&IntentPath::Plugin(to.clone()))
        ),
        (Operation::Rewind(_) | Operation::Scaffold, DevelopmentError::Partial { written, .. })
            if !written.is_empty() =>
        {
            format!("Stopped before finishing. {}", completed(written))
        }
        (Operation::Apply | Operation::Startup | Operation::Rename { .. }, _) => registered.into(),
        (Operation::Rewind(_) | Operation::Scaffold, _) => "Nothing was written.".into(),
        (Operation::History | Operation::Status, _) => String::new(),
    }
}

/// The facts of one failure, without steps; nested failures use the same sentences.
fn facts(error: &DevelopmentError) -> String {
    match error {
        DevelopmentError::Entry(error) => format!("{} {}.", location(&error.path), error.problem),
        DevelopmentError::Build { name, failure } => {
            build(&IntentPath::Plugin(name.clone()), failure)
        }
        DevelopmentError::Registry(error) => registry(error),
        DevelopmentError::Store(error) => format!("The host's storage failed: {error}."),
        DevelopmentError::Corrupt(reason) => format!("Stored content is corrupt: {reason}."),
        DevelopmentError::Host(reason) => format!("The host failed: {reason}."),
        DevelopmentError::NameTaken { name } => {
            format!("{} is already registered or reserved.", code(name))
        }
        DevelopmentError::DirectoryExists { name } => {
            format!(
                "{} already exists.",
                path(&IntentPath::Plugin(name.clone()))
            )
        }
        DevelopmentError::NoSource { name } => format!(
            "{} has no registered source directory; only plugins with source can be renamed.",
            code(name)
        ),
        DevelopmentError::AmbiguousRename { missing, added, .. } => format!(
            "Registered {} {} missing while {} {} new, so registering cannot tell a rename from a removal and a new plugin.",
            paths(missing),
            if missing.len() == 1 { "is" } else { "are" },
            paths(added),
            if added.len() == 1 { "is" } else { "are" },
        ),
        DevelopmentError::Preparation(errors) => {
            let failures: String = errors
                .iter()
                .map(|error| format!("\n- {}", facts(error)))
                .collect();
            format!("These paths cannot be prepared:{failures}")
        }
        DevelopmentError::Moved(source)
        | DevelopmentError::Partial { source, .. }
        | DevelopmentError::NodeStands { source, .. } => facts(source),
        DevelopmentError::RewindScope {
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
        DevelopmentError::ComparedScopes { from, to } => format!(
            "{} and {} cannot be compared: one registers the paths every node shares, the other this node's own.",
            history::point(Some(from)),
            history::point(Some(to))
        ),
        DevelopmentError::RewindRefused { conflicts, .. } => refused(conflicts),
        DevelopmentError::RewindPath { path: target } => format!(
            "{} cannot be rewound: neither registration has it.",
            path(target)
        ),
        DevelopmentError::RewindCollision { path: target } => format!(
            "Two different plugins would be written to {}.",
            path(target)
        ),
        DevelopmentError::RewindContent {
            path: target,
            unavailable,
        } => format!(
            "{} cannot be read from {}.",
            path(target),
            history::unavailable(unavailable)
        ),
        DevelopmentError::WriteConflicts { path, conflicts } => format!(
            "{} holds entries the host does not own:{}",
            location(path),
            list(conflicts)
        ),
        DevelopmentError::Conflicted { conflicts, .. } => {
            let items: String = conflicts
                .iter()
                .map(|conflict| {
                    let changed_by = &conflict.changed_by;
                    format!(
                        "\n- {}: registration {}, {}",
                        path(&conflict.path),
                        changed_by.registration,
                        super::offered(&changed_by.initiator, &changed_by.node)
                    )
                })
                .collect();
            format!(
                "These paths hold unregistered changes, and a later registration changed them as well:{items}"
            )
        }
        DevelopmentError::Cancelled => "Cancelled.".into(),
    }
}

fn build(target: &IntentPath, failure: &BuildFailure) -> String {
    match failure {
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

/// Why this node does not run a registration the control plane accepted, as a sentence.
///
/// The registration stands, so what an operation is told as its rejection is said here of
/// what the node would run; every other reason reads as it does for an operation.
pub(super) fn unfollowed(reason: &RegistryError) -> String {
    match reason {
        RegistryError::Rejected(rejected) => format!(
            "What it would then run does not pass this node's checks: {}.",
            causes(rejected)
        ),
        other => registry(other),
    }
}

/// What a failure of the registry says of the operation that met it.
fn registry(error: &RegistryError) -> String {
    match error {
        RegistryError::Rejected(rejected) => format!("Rejected: {}.", causes(rejected)),
        RegistryError::Conflict(_) => "Another change was registered first.".into(),
        RegistryError::UnknownRegistration {
            registration,
            latest,
        } => format!(
            "Registration {registration} does not exist; the latest is registration {latest}."
        ),
        RegistryError::UnknownNodeRegistration {
            registration,
            latest,
        } => match latest {
            Some(latest) => format!(
                "Registration {registration} does not exist; the latest of this node's own is registration {latest}."
            ),
            None => format!(
                "Registration {registration} does not exist: this node has registered nothing of its own."
            ),
        },
        RegistryError::OtherNode { registration, node } => format!(
            "Registration {registration} is of node {}'s own paths, which only that node holds; this node is {}.",
            code(&registration.node),
            code(node)
        ),
        RegistryError::UnknownPlugin(name) => format!("{} is not registered.", code(name)),
        RegistryError::NoRollbackTarget => "No registration can be rolled back.".into(),
        RegistryError::Stopped => "Cancelled.".into(),
        RegistryError::Config(error) => {
            format!(
                "{}: {}.",
                code(&format!("[{}]", error.table)),
                error.message
            )
        }
        RegistryError::NodeConfig(error) => format!(
            "{} in {}: {}.",
            code(&format!("[{}]", error.table)),
            path(&IntentPath::Node(NodeUnit::Configuration)),
            error.message
        ),
        RegistryError::FactoryNotShipped(name) => format!(
            "A registration gives {} this host's factory code, and this host ships none for it.",
            code(name)
        ),
        RegistryError::Unobtained(Unobtained { unreached, .. }) => {
            let unanswered = match &unreached[..] {
                [] => String::new(),
                nodes => {
                    let nodes: Vec<_> = nodes.iter().map(|node| code(node)).collect();
                    format!("; no answer came from {}", nodes.join(", "))
                }
            };
            format!(
                "This node lacks code it would then run, and no other node gave it{unanswered}."
            )
        }
        RegistryError::NoRegistrations
        | RegistryError::Intent(_)
        | RegistryError::Store(_)
        | RegistryError::Control(_)
        | RegistryError::FactoryIdentity(_)
        | RegistryError::EmptyRequest
        | RegistryError::NotFactory(_)
        | RegistryError::FactoryRemoval(_)
        | RegistryError::UnknownGeneration(_)
        | RegistryError::Bootstrap(_)
        | RegistryError::TableOwner(_) => format!("The plugin registry failed: {error}."),
    }
}

fn refused(blocked: &[RewindConflict]) -> String {
    let entries: String = blocked
        .iter()
        .map(|blocked| list(&blocked.conflicts))
        .collect();
    format!("These entries block the rewind:{entries}")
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

fn paths(names: &[enco_core::PluginName]) -> String {
    names
        .iter()
        .map(|name| path(&IntentPath::Plugin(name.clone())))
        .collect::<Vec<_>>()
        .join(", ")
}
