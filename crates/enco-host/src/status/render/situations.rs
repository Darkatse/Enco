//! One template per situation: a bold "path — situation" line, then one sentence per fact.
use super::{capitalized, code, offered, path, sentence, voters};
use crate::{
    development::FollowFailure,
    status::{AttentionKind, Divergence, GenerationFailure, Said, StopCause},
};
use enco_core::{ContentHash, IntentPath, NodeName, PluginActivation, PluginCode};
use enco_kernel::{
    Cause, DeclinedAlignment, HeldUp, HeldUpCause, MisnamedNode, MisnamedNodes, NotFullNode,
    Unavailable, described, why_missing,
};

#[expect(clippy::too_many_lines, reason = "one template per situation")]
pub(super) fn facts(kind: &AttentionKind<'_>) -> String {
    match kind {
        AttentionKind::New { path: target } => {
            format!("**{} — new, not registered.**", path(target))
        }
        AttentionKind::Unregistered {
            path: target,
            registration,
        } => format!(
            "**{} — unregistered changes.** The files in the home differ from registration {registration}.",
            path(target)
        ),
        AttentionKind::Unbuilt {
            path: target,
            registration,
        } => format!(
            "**{} — changed source, not built yet.** A build decides whether its code differs from registration {registration}; {} registers only a real change.",
            path(target),
            code(crate::development::APPLY)
        ),
        AttentionKind::Removed {
            path: target,
            registration,
            running,
            factory,
        } => removed(target, *registration, *running, *factory),
        AttentionKind::FileRemoved {
            path: target,
            registration,
        } => format!(
            "**{} — file removed.** Registration {registration} registered it, and it stays registered until the removal is.",
            path(target)
        ),
        AttentionKind::RolledBack {
            path: target,
            running,
            registered,
            cause,
            factory,
        } => rolled_back(target, running, registered, cause, *factory),
        AttentionKind::Diverged {
            path: target,
            divergence,
            factory,
        } => diverged(target, divergence, *factory),
        AttentionKind::Stopped {
            path: target,
            cause,
            factory,
        } => stopped(target, cause, *factory),
        AttentionKind::FactoryUnregistered { path: target } => format!(
            "**{} — factory code not registered.** This host ships factory code for it, and no registration has chosen it, so nothing runs under the name. The next registration of the home carries it; if that registration is rejected, the rejection names the cause.",
            path(target)
        ),
        AttentionKind::FactoryNotShipped {
            path: target,
            registration,
            running,
        } => not_shipped(target, *registration, running.as_ref()),
        AttentionKind::AlignmentDeclined { declined } => not_aligned(declined),
        AttentionKind::ConfigurationDiverged {
            running,
            registered,
        } => format!(
            "**{} — not running the registered configuration.** The configuration from registration {} runs; registration {} registered a newer one. Registering any edit to {} makes the whole file run, newer parts included.",
            path(&IntentPath::Configuration),
            running,
            registered,
            path(&IntentPath::Configuration)
        ),
        AttentionKind::UnservedUse { usage } => format!(
            "**{} — cannot be served.** Cause: {}.",
            code(&usage.user),
            usage.cause
        ),
        AttentionKind::InvalidTable { error } => format!(
            "**{} — {} cannot be read by this host.** Cause: {}. What it configures stays stopped.",
            path(&IntentPath::Configuration),
            code(&format!("[{}]", error.table)),
            error.message
        ),
        AttentionKind::HomeBehind {
            path: target,
            registration,
            failed,
        } => format!(
            "**{} — not updated to registration {registration}.** {}",
            path(target),
            unfollowed(failed)
        ),
        AttentionKind::Conflicted {
            path: target,
            changed_by,
        } => format!(
            "**{} — conflicts with registration {}.** The home holds unregistered changes to it, and that registration changed it as well: {}.",
            path(target),
            changed_by.registration,
            offered(&changed_by.initiator, &changed_by.node)
        ),
        AttentionKind::Unusable {
            path: target,
            error,
        } => format!(
            "**{} — cannot be used as it is.** {}",
            path(target),
            sentence(error)
        ),
        AttentionKind::PluginsUnreadable { error } => format!(
            "**Plugin directories cannot be read.** {}",
            sentence(error)
        ),
        AttentionKind::ProfilesUnreadable { error } => format!(
            "**Profile instructions cannot be listed.** {}",
            sentence(error)
        ),
        AttentionKind::SafeMode => "**Safe mode is on.** The owner turned it on. Only recovery tools are offered, and plugins that have factory code run it.".into(),
        AttentionKind::Behind {
            registration,
            latest,
            reason,
        } => format!(
            "**This node runs registration {registration} and could not move to registration {latest}.** {} Until it can, it keeps running what it ran, with the standing instructions of registration {registration}. {} The table below compares the home with the latest registration.",
            super::errors::not_run(reason),
            super::tries_again()
        ),
        AttentionKind::ControlPlaneUnavailable { unavailable } => {
            let what = match unavailable {
                Unavailable::Stopped { reason } => {
                    format!("**Control plane stopped.** Cause: {reason}.")
                }
                Unavailable::OutOfReach { missing } => format!(
                    "**Control plane out of reach.** {} The Nodes list says how the link stands with each node.",
                    sentence(&why_missing(missing))
                ),
            };
            format!(
                "{what} Creating or archiving a root Session, registering the shared intent, setting a Space secret, saving or changing a memory, having a node join, removing a member and changing who votes fail meanwhile. The Sessions here go on for a while; the Nodes list says until when."
            )
        }
        AttentionKind::VoterIndispensable { node, others } => format!(
            "**Nothing can be decided without {}.** {}",
            code(node),
            voters::indispensable(node, others)
        ),
        AttentionKind::SchedulerStopped { reason } => {
            format!("**Scheduler stopped.** Cause: {reason}. Reminders are not delivered.")
        }
        AttentionKind::SecretMissing { secret } => format!(
            "**Secret {} is not open on this node.** Read here by {}. Once the owner sets it, what reads it works without a registration.",
            code(&secret.name),
            super::secrets::readers(&secret.readers)
        ),
        AttentionKind::SessionStopped { name, reason } => format!(
            "**Session {} stopped.** Cause: {}. Messages to it are rejected.",
            code(name),
            reason
        ),
        AttentionKind::CopyStopped {
            root,
            holder,
            reason,
        } => format!(
            "**This node's copy of Session {} stopped.** The Session is on {}. Cause: {reason}. What it and its children do there from then on is not seen here until the cause is repaired and Enco restarts on this node.",
            code(root),
            code(holder)
        ),
        AttentionKind::InputsHeldUp {
            root,
            holder,
            held_up: HeldUp { inputs, cause },
            holder_absent,
        } => format!(
            "**{} for Session {} here.** The Session is on {}, {}",
            match inputs {
                1 => "1 input waits".into(),
                inputs => format!("{inputs} inputs wait"),
            },
            code(root),
            code(holder),
            match cause {
                HeldUpCause::NotConnected if *holder_absent =>
                    "which is out of contact. What waits goes there if it is back soon; otherwise the Session goes on at another node.".into(),
                HeldUpCause::NotConnected =>
                    "which is not connected with this node. What waits goes there once it is.".into(),
                HeldUpCause::Unheard =>
                    "and nothing it did there has arrived here yet. What waits goes there once something has.".into(),
                HeldUpCause::Failed { reason } => format!(
                    "which has not taken what waits. Cause: {reason}. This node goes on trying."
                ),
            }
        ),
        AttentionKind::CannotGoOn {
            root,
            holder,
            obstacle,
        } => format!(
            "**This node cannot go on with Session {}, in which there is something to do.** The Session is on {}, which is out of contact. {}",
            code(root),
            code(holder),
            sentence(&super::cannot_hold(obstacle, "here"))
        ),
        AttentionKind::NodeAbsent { node, only_votes } => format!(
            "**{} is out of contact.** It is meant to be there all the time; the Nodes list says since when. {}",
            code(node),
            if *only_votes {
                "It only votes. Until it is back, the Space can spare one voting node less."
            } else {
                "If it stays away, its Sessions go on at other nodes as soon as there is something to do in them."
            }
        ),
        AttentionKind::PortsUnbound { ports } => format!(
            "**This node does not listen on {}, which its record declares.** It listens where its record declared when Enco started, so the other members cannot dial it there until Enco restarts.",
            super::udp_ports(ports)
        ),
        AttentionKind::RelayNotServed { url, why } => format!(
            "**This node does not serve its relay at {}.** Cause: {}. The other members cannot use it until it does.",
            code(url.as_str()),
            super::link::not_served(why)
        ),
        AttentionKind::SecretsKnownToRemovedNode {
            removed,
            name_taken,
        } => format!(
            "**{}{}, which was removed from the Space, can still use {}.** A removal takes back no value the node has read. A secret leaves this list once it has been set again or removed.",
            if *name_taken { "An earlier " } else { "" },
            code(&removed.name),
            super::listed(&removed.knows)
        ),
        AttentionKind::MisnamedNodes { entry } => misnamed_nodes(entry),
        AttentionKind::OtherNode { node, says } => other_node(node, says),
    }
}

/// An entry of the configuration that names nodes on which it is in effect no more.
fn misnamed_nodes(MisnamedNodes { table, nodes }: &MisnamedNodes) -> String {
    let named = nodes.iter().map(|MisnamedNode { name, why }| match why {
        NotFullNode::Unknown => format!("{} (no longer in the Space)", code(name)),
        NotFullNode::Witness => format!("{} (only votes)", code(name)),
    });
    let named: Vec<_> = named.collect();
    let gone = nodes.iter().any(|node| node.why == NotFullNode::Unknown);
    let has_to_go = if gone {
        "A node that joins under the same name takes the entry up, unless it only votes. Otherwise the name has to go"
    } else {
        "The name has to go"
    };
    format!(
        "**{} names {}.** {has_to_go}: a changed {} is not registered while it names a node that is not in the Space or only votes.",
        code(&format!("[{table}]")),
        named.join(", "),
        path(&IntentPath::Configuration)
    )
}

/// What another node said of itself, with the lines of its own status under the item.
fn other_node(node: &NodeName, says: &Said<'_>) -> String {
    let node = code(node);
    match says {
        Said::ControlPlaneStopped { reason } => format!(
            "**The control plane has stopped on {node}.** Cause: {reason}. Until Enco restarts there, {node} applies nothing more, so it learns of no later registration or memory."
        ),
        Said::Behind {
            registration,
            latest,
            reason,
        } => format!(
            "**{node} runs registration {registration} and could not move to registration {latest}.** Any later registration, whichever node makes it, has it try again. {}",
            its_status([*reason])
        ),
        Said::NotAsRegistered { lines } => format!(
            "**On {node}, not everything runs as registered.** {}",
            its_status(lines.iter().map(String::as_str))
        ),
    }
}

/// Lines of another node's own status, as a list under the item that quotes them.
///
/// The list ends with a line break, so what follows the item is set apart from it by an empty
/// line and does not read as one more of that node's lines.
fn its_status<'a>(lines: impl IntoIterator<Item = &'a str>) -> String {
    let lines = lines.into_iter().map(|line| format!("\n   - {line}"));
    format!("Its status says:{}\n", lines.collect::<String>())
}

/// Why home following could not write a unit.
fn unfollowed(failed: &FollowFailure) -> String {
    match failed {
        FollowFailure::Content { cause } => format!(
            "The registered content could not be read: {}.",
            super::history::content_failure(cause)
        ),
        FollowFailure::Entry { error } => sentence(error),
        FollowFailure::Conflicts { conflicts } => format!(
            "These entries stand in the way:{}",
            super::errors::list(conflicts)
        ),
    }
}

fn removed(
    target: &IntentPath,
    registration: enco_core::RegistrationId,
    running: bool,
    factory: bool,
) -> String {
    let mut out = format!(
        "**{} — directory removed.** Registration {registration} registered its source.",
        path(target)
    );
    if running {
        out.push_str(" The plugin still runs.");
    }
    out.push_str(if factory {
        " Registering the removal returns it to this host's factory code."
    } else {
        " Registering the removal stops it."
    });
    out
}

fn not_aligned(declined: &DeclinedAlignment) -> String {
    let paths = declined
        .plugins
        .iter()
        .map(|name| path(&IntentPath::Plugin(name.clone())))
        .collect::<Vec<_>>()
        .join(", ");
    let subject = if declined.plugins.len() == 1 {
        "It keeps"
    } else {
        "They keep"
    };
    format!(
        "**{paths} — not moved to this host's factory code.** {subject} running another host's factory code, because the move was declined: {}. Enco checks again whenever it catches up with a registration, and when it restarts.",
        Cause::joined(&declined.causes)
    )
}

fn not_shipped(
    target: &IntentPath,
    registration: enco_core::RegistrationId,
    running: Option<&PluginActivation>,
) -> String {
    let running = match running {
        Some(running) => format!("It keeps running {}.", described(running.code(), None)),
        None => "Nothing runs.".into(),
    };
    format!(
        "**{} — this host ships no factory code for it.** Registration {registration} made it follow the host. {running}",
        path(target)
    )
}

fn rolled_back(
    target: &IntentPath,
    running: &PluginActivation,
    registered: &PluginActivation,
    cause: &GenerationFailure<'_>,
    factory: Option<ContentHash>,
) -> String {
    let consequence = match cause {
        GenerationFailure::Code { .. } => "Registering the same source again changes nothing.",
        GenerationFailure::Settings { .. } => {
            "Registering the same settings again changes nothing."
        }
        GenerationFailure::CodeAndSettings { .. } => {
            "Registering the same source and settings again changes nothing."
        }
        GenerationFailure::Factory { .. } => {
            "Only a change of host changes factory code; editing source and registering does not."
        }
    };
    format!(
        "**{} — rolled back to {}.** {} failed: {}. {consequence}",
        path(target),
        described(running.code(), factory),
        failed(registered, cause, factory),
        cause.failure().message,
    )
}

/// What a failed generation brought, as the subject of a sentence.
fn failed(
    registered: &PluginActivation,
    cause: &GenerationFailure<'_>,
    factory: Option<ContentHash>,
) -> String {
    let registration = registered.registration().map_or_else(
        || "The registered code".into(),
        |id| format!("Registration {id}"),
    );
    match cause {
        GenerationFailure::Code { .. } => format!("{registration}'s code"),
        GenerationFailure::Settings { .. } => format!("{registration}'s settings"),
        GenerationFailure::CodeAndSettings { code, .. } => {
            format!("{registration}'s settings with registration {code}'s code")
        }
        GenerationFailure::Factory { .. } => capitalized(&described(registered.code(), factory)),
    }
}

fn diverged(
    target: &IntentPath,
    divergence: &Divergence<'_>,
    factory: Option<ContentHash>,
) -> String {
    let named = |activation: &PluginActivation| described(activation.code(), factory);
    match divergence {
        Divergence::Name {
            running,
            registered,
            registration,
        } => format!(
            "**{} — runs as {}.** Registration {registration} named it {}; the running name comes from an earlier registration.",
            path(target),
            code(running),
            code(registered)
        ),
        Divergence::Code {
            running,
            registered,
        } => format!(
            "**{} — runs {}, not the registered {}.** Registering the same source again changes nothing.",
            path(target),
            named(running),
            short(registered, factory)
        ),
        Divergence::Settings {
            running,
            registered,
        } => format!(
            "**{} — runs {}, not the registered {}.** Their settings differ.",
            path(target),
            named(running),
            short(registered, factory)
        ),
        Divergence::Unregistered {
            running,
            removed_by,
        } => format!(
            "**{} — runs but is not registered.** Registration {removed_by} removed it; it runs {} again.",
            path(target),
            named(running)
        ),
    }
}

/// Registered code after "the registered": its number, or factory code.
fn short(registered: &PluginActivation, factory: Option<ContentHash>) -> String {
    match registered.code() {
        PluginCode::Generation {
            registration,
            factory: None,
        } => registration.to_string(),
        code @ (PluginCode::Generation { .. } | PluginCode::Factory { .. }) => {
            described(code, factory)
        }
    }
}

fn stopped(target: &IntentPath, cause: &StopCause<'_>, factory: Option<ContentHash>) -> String {
    let facts = match cause {
        StopCause::Failed { registered, cause } => format!(
            "{} failed: {}. Nothing earlier can run.",
            failed(registered, cause, factory),
            cause.failure().message
        ),
        StopCause::Unavailable {
            selected,
            causes: unavailable,
        } => format!(
            "This host cannot run {}: {}.",
            described(selected.code(), factory),
            Cause::joined(unavailable)
        ),
        StopCause::NotRunning { registered } => match registered.registration() {
            Some(registration) => format!(
                "Registration {registration} registered it, but nothing runs. Registering the same source again changes nothing."
            ),
            None => "The host selected factory code, but nothing runs.".into(),
        },
    };
    format!("**{} — stopped.** {facts}", path(target))
}
