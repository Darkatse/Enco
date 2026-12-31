//! Operational documents render complete facts and purpose-bearing actions; nothing here decides.
//!
//! The JSON of a history answer, which carries next steps, is written beside its document.
mod actions;
mod background;
mod channels;
mod environment;
mod errors;
mod history;
mod link;
mod member;
mod overview;
mod report;
mod secrets;
mod situations;
mod status;
mod takeover;
mod voters;
use super::{CallStep, FixTarget, Invocation, OwnerAction, Step, Steps};
use crate::{
    development::{APPLY, HomeState, Meaning, SettingsComparison},
    markdown::{cell, code, fence, location, path, quoted, table_of},
};
pub(crate) use actions::interrupted_document;
pub use actions::registration_document;
use enco_core::{Health, HoldObstacle, Initiator, InstructionsFile, IntentPath, NodeName, Scope};
use enco_kernel::name_list;
pub use link::removal_document;
pub use overview::{OwnerAt, Waiting};
use std::{borrow::Cow, ops::Deref};

/// How the owner declares an address where the other members reach a node, given on that node.
const DECLARE_ADDRESS: &str = "enco node set --address <ip:port>";
/// How the owner has a node run a relay for the Space, given on that node.
const DECLARE_RELAY: &str = "enco node set --relay <https://host:port>";

fn caller(initiator: &Initiator) -> String {
    match initiator {
        Initiator::Owner { .. } => "by the owner".into(),
        Initiator::Host => "by the host".into(),
        Initiator::Agent { session, .. } => format!("by the Agent in {}", code(&session.name)),
    }
}

/// Who offered a registration, on which node, and the reason given for it.
fn offered(initiator: &Initiator, node: &NodeName) -> String {
    let mut text = format!("{} on node {}", caller(initiator), code(node));
    if let Some(reason) = initiator.reason() {
        text.push_str(&format!(" · {}", quoted(reason.as_str())));
    }
    text
}

/// When a node that does not run the latest registration tries again to move to it.
fn tries_again() -> String {
    format!(
        "It tries again when another registration is accepted, whichever node made it, when this node's secrets change, when Enco restarts, before a rollback on this node, and when {} on this node finds nothing to register.",
        code(APPLY)
    )
}

/// What keeps a node from going on with a tree, as a clause; `place` is how the node is meant,
/// "here" or "there".
fn cannot_hold(obstacle: &HoldObstacle, place: &str) -> String {
    match obstacle {
        HoldObstacle::NoReplyModel { session, profile } => format!(
            "none of the reply models of profile {}, which {} is set to use, is available {place}",
            code(profile.as_str()),
            code(session)
        ),
        HoldObstacle::CopyStopped => format!(
            "the copy of it {place} has stopped, and goes on only after Enco restarts {place}"
        ),
    }
}

/// `names` as code, one after another.
fn listed(names: &[impl Deref<Target = str>]) -> String {
    let names: Vec<_> = names.iter().map(|name| code(name)).collect();
    names.join(", ")
}

/// `ports` as one phrase: "UDP port `4433`", or "UDP ports `4433`, `4434`".
fn udp_ports(ports: &[u16]) -> String {
    let listed: Vec<_> = ports.iter().map(|port| code(&port.to_string())).collect();
    match listed.as_slice() {
        [port] => format!("UDP port {port}"),
        ports => format!("UDP ports {}", ports.join(", ")),
    }
}

/// A generation's health on this node, as a table cell or a tag after its name.
fn health(health: &Health) -> &'static str {
    match health {
        Health::Trial => "on trial",
        Health::Healthy => "healthy",
        Health::Failed { .. } => "failed",
    }
}

fn home_state(state: &HomeState) -> Cow<'static, str> {
    match state {
        HomeState::Registered => "matches".into(),
        HomeState::Behind { failed: None } => "not updated yet".into(),
        HomeState::Behind { failed: Some(_) } => "update failed".into(),
        HomeState::Added => "new".into(),
        HomeState::Modified {
            meaning: Meaning::Same,
        } => "text-only changes".into(),
        HomeState::Modified {
            meaning: Meaning::Different,
        } => "changed".into(),
        HomeState::Modified {
            meaning: Meaning::Unknown,
        } => "changed · not built".into(),
        HomeState::Removed => "removed".into(),
        HomeState::Conflicted { changed_by } => {
            format!("conflicts with registration {}", changed_by.registration).into()
        }
        HomeState::Unusable(_) => "cannot be used".into(),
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

/// `step` as words; `node` names this node when whoever reads them is on another.
fn step(step: &Step, node: Option<&NodeName>) -> String {
    match step {
        Step::Call(call) => {
            let purpose = match call {
                CallStep::Review => "review with",
                CallStep::Compare(_) => "compare with",
                CallStep::List(_) => "list registrations with",
                CallStep::Show(_) => "see one registration in full with",
                CallStep::Register => "register with",
                CallStep::RegisterRemoval => "register the removal with",
                CallStep::CatchUp => "have this node try again with",
                CallStep::Discard { .. } => "discard them with",
                CallStep::KeepRunning { .. } => "keep what runs with",
                CallStep::Restore { .. } => "bring it back with",
                CallStep::Rewind(_) => "rewind with",
                CallStep::Overwrite { .. } => "overwrite them with",
                CallStep::RecordName { .. } => "record the running name with",
                CallStep::Rename { .. } => "rename it with",
                CallStep::TakeOver { .. } => "take it over with",
                CallStep::Recheck => "check again with",
                CallStep::NodeStatus { .. } => "see what to do there with",
            };
            format!("{purpose} {}", invocation(&call.invocation(node)))
        }
        Step::Fix(target) => fix(target),
        Step::AskOwner(action) => ask(action),
    }
}

fn fix(target: &FixTarget) -> String {
    let table = |scope, name: &str| format!("fix {}", table_of(scope, name));
    match target {
        FixTarget::Source { name } => format!(
            "fix the source in {}",
            path(&IntentPath::Plugin(name.clone()))
        ),
        FixTarget::PluginSettings { name } => table(
            Scope::Space,
            &format!("{}.{name}", enco_kernel::PLUGIN_SETTINGS_TABLE.name()),
        ),
        FixTarget::SourceOrSettings { name } => format!(
            "fix whichever the failure comes from: the source in {} or {}",
            path(&IntentPath::Plugin(name.clone())),
            table_of(
                Scope::Space,
                &format!("{}.{name}", enco_kernel::PLUGIN_SETTINGS_TABLE.name())
            )
        ),
        FixTarget::Tool { name, plugins } => format!(
            "let only one of {} export the tool {}, by changing the source or the settings of the others",
            listed(plugins),
            code(name)
        ),
        FixTarget::Endpoint { name } => table(
            Scope::Space,
            &format!("{}.{name}", enco_kernel::ENDPOINT_TABLE.name()),
        ),
        FixTarget::Table { scope, name } => table(*scope, name),
        FixTarget::Environment => format!(
            "{}, or in {} for this node alone, whose entries win",
            table(Scope::Space, enco_kernel::ENV_TABLE.name()),
            path(&Scope::Node.configuration())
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
        FixTarget::RecoveryTools => "repair with the recovery tools".into(),
        FixTarget::IgnoredEntries => {
            "move the listed ignored entries out of the affected paths".into()
        }
        FixTarget::RemoveDirectory { path: target } => format!("delete {}", path(target)),
        FixTarget::SeparateNames { path: target } => {
            format!("rename the plugin now at {}", path(target))
        }
    }
}

fn ask(action: &OwnerAction) -> String {
    match action {
        OwnerAction::Restart => "ask the owner to restart Enco".into(),
        OwnerAction::RepairRegistered => "ask the owner to repair what is registered, not this home: register the fix on any node, and have this node run it with the host it last ran on, if there is one".into(),
        OwnerAction::SetRelay { url } => format!(
            "ask the owner to run {}, which issues a certificate of this node's relay key",
            code(&format!("enco node set --relay {url}"))
        ),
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
        OwnerAction::ReplaceSecrets { names } => match names.as_slice() {
            [name] => format!(
                "ask the owner to replace the value of {} at the service it is for, and to set the new one with {}",
                code(name),
                code(&format!("enco secret set {name}"))
            ),
            names => format!(
                "ask the owner to replace the values of {} at the services they are for, and to set each new one with {}",
                listed(names),
                code("enco secret set <NAME>")
            ),
        },
        OwnerAction::Toolchain { name } => format!(
            "ask the owner to install the Rust toolchain that building {} needs",
            code(name)
        ),
        OwnerAction::HostFault => "ask the owner to look into this host failure".into(),
        OwnerAction::Reconnect { node } => format!(
            "ask the owner to bring this node back into contact with {}; the status lists how the link stands with it",
            code(node)
        ),
        OwnerAction::ReconnectEnough { nodes } => format!(
            "ask the owner to bring this node back into contact with enough of {}; the status lists how the link stands with each",
            name_list(nodes)
        ),
        OwnerAction::SameSpaceVersion { node } => format!(
            "ask the owner to run Enco builds of one Space version on this node and {}",
            code(node)
        ),
        OwnerAction::MakeReachable { nodes } => format!(
            "ask the owner to declare an address on one of {} with {}, or to run a relay on one that can be reached from outside with {}",
            name_list(nodes),
            code(DECLARE_ADDRESS),
            code(DECLARE_RELAY)
        ),
        OwnerAction::BringBack { node } => format!(
            "ask the owner to see what became of {}, and to bring it back into contact",
            code(node)
        ),
        OwnerAction::TakeOverElsewhere { root } => format!(
            "ask the owner to run {} on a node that can go on with it",
            code(&format!("enco takeover {root}"))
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

fn sequence(steps: &[Step], node: Option<&NodeName>) -> String {
    let steps: Vec<_> = steps.iter().map(|it| step(it, node)).collect();
    steps.join(", then ")
}

/// `steps` as a sentence; `node` names this node, where they are to be taken, when whoever reads
/// them is on another.
fn next(steps: &Steps, node: Option<&NodeName>) -> String {
    if steps.is_empty() {
        return String::new();
    }
    let place = node.map(|node| format!(", on {}", code(node)));
    let place = place.unwrap_or_default();
    let mut result = format!("Next{place}: {}", sequence(&steps.first, node));
    if let Some(alternative) = &steps.alternative {
        result.push_str(&format!("; or {}", sequence(alternative, node)));
    }
    result.push('.');
    result
}

/// `clause`, such as an error's message, as a sentence.
fn sentence(clause: &impl std::fmt::Display) -> String {
    format!("{}.", capitalized(&clause.to_string()))
}

fn capitalized(text: &str) -> String {
    let mut characters = text.chars();
    characters
        .next()
        .map(|first| first.to_uppercase().chain(characters).collect())
        .unwrap_or_default()
}
