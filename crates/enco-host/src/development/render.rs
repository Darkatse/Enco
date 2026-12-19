//! Operational documents render complete facts and purpose-bearing actions; nothing here decides.
mod actions;
mod causes;
mod environment;
mod errors;
mod history;
mod link;
mod report;
mod secrets;
mod situations;
mod status;
use super::{HomeComparison, Invocation, SettingsComparison};
use crate::status::{CallStep, FixTarget, OwnerAction, Step, Steps};
pub use actions::registration_document;
pub(super) use causes::causes;
use enco_core::{Health, Initiator, InstructionsFile, IntentPath, NodeUnit};
pub(super) use errors::failure;

fn caller(initiator: &Initiator) -> String {
    match initiator {
        Initiator::Owner { .. } => "by the owner".into(),
        Initiator::Host => "by the host".into(),
        Initiator::Agent { session, .. } => format!("by the Agent in {}", code(&session.name)),
    }
}

/// A reason is quoted data, written as a JSON string.
fn quoted(text: &str) -> String {
    serde_json::Value::from(text).to_string()
}

/// The shortest run of backticks longer than any run inside `text`, at least `minimum` long.
fn fence(text: &str, minimum: usize) -> String {
    let longest = text
        .split(|character| character != '`')
        .map(str::len)
        .max()
        .unwrap_or(0);
    "`".repeat((longest + 1).max(minimum))
}

/// `text` as literal text; Markdown has no empty code span, so empty text is `""`.
fn code(text: &str) -> String {
    if text.is_empty() {
        return "\"\"".into();
    }
    let fence = fence(text, 1);
    if fence.len() == 1 {
        format!("{fence}{text}{fence}")
    } else {
        format!("{fence} {text} {fence}")
    }
}
fn path(value: &IntentPath) -> String {
    code(&value.to_string())
}

/// When a node that does not run the latest registration tries again to move to it.
fn tries_again() -> String {
    format!(
        "It tries again when another registration is accepted, whichever node made it, when this node's secrets change, when Enco restarts, before a rollback on this node, and when {} on this node finds nothing to register.",
        code(super::APPLY)
    )
}
fn location(value: &std::path::Path) -> String {
    code(&value.display().to_string())
}
fn cell(text: &str) -> String {
    text.replace('|', "\\|").replace('\n', "<br>")
}
/// A generation's standing on this node, as a table cell or a tag after its name.
fn health(health: &Health) -> &'static str {
    match health {
        Health::Trial => "on trial",
        Health::Healthy => "healthy",
        Health::Failed { .. } => "failed",
    }
}

fn comparison(comparison: &HomeComparison) -> &'static str {
    match comparison {
        HomeComparison::Same => "matches",
        HomeComparison::TextOnly => "text-only changes",
        HomeComparison::Changed => "changed",
        HomeComparison::Unbuilt => "changed · not built",
        HomeComparison::Removed => "removed",
        HomeComparison::Absent => "no directory",
        HomeComparison::Unreadable(_) => "cannot be used",
    }
}
fn settings(comparison: SettingsComparison) -> Option<&'static str> {
    match comparison {
        SettingsComparison::Same => None,
        SettingsComparison::Changed => Some("settings changed"),
        SettingsComparison::Unknown => Some("settings cannot be compared"),
    }
}

#[expect(
    clippy::expect_used,
    reason = "tool arguments are structs of strings, numbers and sequences with string keys, which JSON always represents"
)]
fn invocation(call: &Invocation) -> String {
    let arguments = serde_json::to_string(&call.arguments).expect("tool arguments serialize");
    code(&format!("{} {arguments}", call.tool))
}

fn step(step: &Step) -> String {
    match step {
        Step::Call(call) => {
            let purpose = match call {
                CallStep::Review(_) => "review with",
                CallStep::Compare(_) => "compare with",
                CallStep::List(_) => "list registrations with",
                CallStep::Show(_) => "see one registration in full with",
                CallStep::Register => "register with",
                CallStep::RegisterRemoval => "register the removal with",
                CallStep::CatchUp => "have this node try again with",
                CallStep::Discard(_) => "discard them with",
                CallStep::KeepRunning(_) => "keep what runs with",
                CallStep::Restore(_) => "bring it back with",
                CallStep::Rewind(_) => "rewind with",
                CallStep::Overwrite(_) => "overwrite them with",
                CallStep::RecordName { .. } => "record the running name with",
                CallStep::Rename { .. } => "rename it with",
                CallStep::TakeOver { .. } => "take it over with",
                CallStep::Recheck => "check again with",
            };
            format!("{purpose} {}", invocation(&call.invocation()))
        }
        Step::Fix(target) => fix(target),
        Step::AskOwner(action) => ask(action),
    }
}

fn fix(target: &FixTarget) -> String {
    let table = |name: String| {
        format!(
            "fix {} in {}",
            code(&format!("[{name}]")),
            path(&IntentPath::Configuration)
        )
    };
    match target {
        FixTarget::Source { name } => format!(
            "fix the source in {}",
            path(&IntentPath::Plugin(name.clone()))
        ),
        FixTarget::PluginSettings { name } => table(format!(
            "{}.{name}",
            enco_kernel::PLUGIN_SETTINGS_TABLE.name()
        )),
        FixTarget::SourceOrSettings { name } => format!(
            "fix whichever the failure comes from: the source in {} or {} in {}",
            path(&IntentPath::Plugin(name.clone())),
            code(&format!(
                "[{}.{name}]",
                enco_kernel::PLUGIN_SETTINGS_TABLE.name()
            )),
            path(&IntentPath::Configuration)
        ),
        FixTarget::Endpoint { name } => {
            table(format!("{}.{name}", enco_kernel::ENDPOINT_TABLE.name()))
        }
        FixTarget::Table { name } => table(name.clone()),
        FixTarget::NodeTable { name } => format!(
            "fix {} in {}",
            code(&format!("[{name}]")),
            path(&IntentPath::Node(NodeUnit::Configuration))
        ),
        FixTarget::Environment => format!(
            "fix {} in {}, or in {} for this node alone, whose entries win",
            code(&format!("[{}]", enco_kernel::ENV_TABLE.name())),
            path(&IntentPath::Configuration),
            path(&IntentPath::Node(NodeUnit::Configuration))
        ),
        FixTarget::Entry { path } => format!("fix {}", location(path)),
        FixTarget::ProfileInstructions { profile } => format!(
            "delete {}, or add {} to {}",
            path(&IntentPath::Instructions(InstructionsFile::Profile(
                profile.clone()
            ))),
            code(&format!(
                "[{}.{profile}]",
                enco_kernel::PROFILE_TABLE.name()
            )),
            path(&IntentPath::Configuration)
        ),
        FixTarget::Name { name } => format!("choose a name other than {}", code(name)),
        FixTarget::References { name } => format!(
            "remove the references to {} from {}",
            code(name),
            path(&IntentPath::Configuration)
        ),
        FixTarget::RecoveryTools => "repair with the recovery tools".into(),
        FixTarget::IgnoredEntries => {
            "move the listed ignored entries out of the affected paths".into()
        }
        FixTarget::RemoveDirectory { path: target } => format!("delete {}", path(target)),
        FixTarget::MoveDirectory { from, to } => {
            format!("move {} back to {}", path(from), path(to))
        }
        FixTarget::SeparateNames { path: target } => format!(
            "rename the plugin now at {} before restoring the earlier one",
            path(target)
        ),
        FixTarget::ReportedBy { node } => format!(
            "if {} names something in {} or a plugin directory, fix it in this node's home",
            code(node),
            path(&IntentPath::Configuration)
        ),
    }
}

fn ask(action: &OwnerAction) -> String {
    match action {
        OwnerAction::Restart => "ask the owner to restart Enco".into(),
        OwnerAction::DisableSafeMode => format!(
            "ask the owner to turn safe mode off with {}",
            code("enco safe-mode off")
        ),
        OwnerAction::FactoryCode { name } => format!(
            "ask the owner to run a host whose factory code for {} works",
            code(name)
        ),
        OwnerAction::ShipFactoryCode { name } => format!(
            "ask the owner to run a host that ships factory code for {}",
            code(name)
        ),
        OwnerAction::Secret { name } => format!(
            "ask the owner to set the secret {} with {}",
            code(name),
            code(&format!("enco secret set {name}"))
        ),
        OwnerAction::Toolchain { name } => format!(
            "ask the owner to install the Rust toolchain that building {} needs",
            code(name)
        ),
        OwnerAction::HostFault => "ask the owner to look into this host failure".into(),
        OwnerAction::Reconnect { node } => format!(
            "ask the owner to bring this node back into contact with {}; the status lists how the link stands with it",
            code(node)
        ),
        OwnerAction::SameSpaceVersion { node } => format!(
            "ask the owner to run Enco builds of one Space version on this node and {}",
            code(node)
        ),
        OwnerAction::RestartNode { node } => {
            format!("ask the owner to restart Enco on {}", code(node))
        }
        OwnerAction::NodeStatus { node } => format!(
            "ask the owner to run {} on {}, which lists what to do there",
            code("enco status"),
            code(node)
        ),
    }
}

fn sequence(steps: &[Step]) -> String {
    steps.iter().map(step).collect::<Vec<_>>().join(", then ")
}

fn next(steps: &Steps) -> String {
    if steps.is_empty() {
        return String::new();
    }
    let mut result = format!("Next: {}", sequence(&steps.first));
    if let Some(alternative) = &steps.alternative {
        result.push_str(&format!("; or {}", sequence(alternative)));
    }
    result.push('.');
    result
}
