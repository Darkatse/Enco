//! Derives the situations that need attention from one complete status, with next steps for each.
//!
//! Situations about what runs come from `runtime`. Nothing here writes text; the renderer does.
use super::{
    Attention, AttentionKind, CallStep, FixTarget, OwnerAction, Repair, Status, Step, Steps,
    control_plane_action, repair,
};
use crate::{
    development::{
        HistoryPoint, HistoryQuery, HomeComparison, InstructionsUnit, NodeUnitStatus, PluginUnit,
        RewindArguments, registry_repair,
    },
    link::LinkStanding,
};
use enco_core::{
    InstructionsFile, IntentPath, NodeId, NodeUnit, PluginName, RegistrationId, RegistrationRef,
};
use enco_kernel::{Cause, Running};
use std::collections::BTreeMap;

mod runtime;

pub(super) fn attention(status: &Status) -> Vec<Attention<'_>> {
    let facts = &status.development;
    let latest = latest(status);
    // A node that has not followed through the latest registration runs otherwise than
    // registered for that reason, which its own situation says: a difference between the two
    // is a situation only once it has.
    let caught_up = facts.followed == facts.registration;
    let mut out = Vec::new();
    behind(status, &mut out);
    home(
        IntentPath::Configuration,
        &facts.configuration.home,
        latest.map(Into::into),
        &mut out,
    );
    if let Some(error) = &facts.plugins_unreadable {
        out.push(Attention {
            kind: AttentionKind::PluginsUnreadable { error },
            next: fix_then_recheck(&error.path),
        });
    }
    for (name, plugin) in &facts.plugins {
        plugin_home(name, plugin, latest, &mut out);
        unregistered_factory(name, plugin, &mut out);
        if caught_up {
            let declined = facts.declined_alignment.as_ref();
            runtime::against_registered(name, plugin, declined, &mut out);
        } else {
            runtime::unserved(name, plugin, &mut out);
        }
    }
    if let Some(declined) = &facts.declined_alignment {
        out.push(Attention {
            kind: AttentionKind::AlignmentDeclined { declined },
            next: repairs(&declined.causes),
        });
    }
    if let Some(error) = &facts.profiles_unreadable {
        out.push(Attention {
            kind: AttentionKind::ProfilesUnreadable { error },
            next: fix_then_recheck(&error.path),
        });
    }
    for (file, unit) in &facts.instructions {
        instructions_home(file, unit, latest, &mut out);
    }
    for (unit, layers) in &facts.node {
        let latest = facts.node_registration.clone().map(Into::into);
        node_home(*unit, layers, latest, &mut out);
    }
    if caught_up {
        configuration_diverged(&facts.configuration, &mut out);
    }
    configuration(&facts.configuration, &mut out);
    secrets(&status.node.secrets, &mut out);
    execution(&status.node.execution, &status.node.links, &mut out);
    out
}

/// The latest registration, when it is the one the registered layer reflects.
///
/// The home is compared with the registered layer, which is read a moment before the control
/// plane is. When a registration was accepted in between, what the home holds beyond that
/// layer may be registered already: the comparison then says nothing about what is
/// unregistered.
fn latest(status: &Status) -> Option<RegistrationId> {
    let at = status.development.registration;
    (status.node.execution.control_plane.registration == Some(at)).then_some(at)
}

/// The situation of a node that stays behind the latest registration.
///
/// A node is behind while registrations wait to be followed through; it needs attention once
/// a try to move to what it would then run has failed, which is when it stays behind. What
/// repairs the reason is what repairs it for a registration that meets it.
fn behind<'a>(status: &'a Status, out: &mut Vec<Attention<'a>>) {
    let development = &status.development;
    let Some(behind) = &development.behind else {
        return;
    };
    if development.followed != development.registration {
        out.push(Attention {
            kind: AttentionKind::Behind {
                registration: development.followed,
                latest: behind.latest,
                reason: &behind.reason,
            },
            next: Steps::sequence(registry_repair(&behind.reason).then_tried()),
        });
    }
}

/// What an instructions file's difference from the registered layer calls for; `latest` as in
/// [`home`].
fn instructions_home<'a>(
    file: &InstructionsFile,
    unit: &'a InstructionsUnit,
    latest: Option<RegistrationId>,
    out: &mut Vec<Attention<'a>>,
) {
    let Some(comparison) = &unit.home else {
        return;
    };
    let path = IntentPath::Instructions(file.clone());
    match (comparison, unit.registered, latest) {
        (HomeComparison::Removed, Some(registration), Some(_)) => {
            out.push(file_removed(path, registration.into()));
        }
        (HomeComparison::Changed, None, Some(_)) => out.push(new_unit(path)),
        (comparison, _, _) => home(path, comparison, latest.map(Into::into), out),
    }
}

/// What a unit of the node's own intent's difference from what the node registers calls for;
/// `latest` is the node's latest own registration.
///
/// The node registers its own intent by itself, so its registered layer is never behind.
fn node_home<'a>(
    unit: NodeUnit,
    layers: &'a NodeUnitStatus,
    latest: Option<RegistrationRef>,
    out: &mut Vec<Attention<'a>>,
) {
    let path = IntentPath::Node(unit);
    match (&layers.home, &layers.registered) {
        (HomeComparison::Removed, Some(registration)) => {
            out.push(file_removed(path, registration.clone().into()));
        }
        (HomeComparison::Changed, None) => out.push(new_unit(path)),
        (comparison, _) => home(path, comparison, latest, out),
    }
}

/// A registered file deleted from the home, whose content `registration` registered.
fn file_removed<'a>(path: IntentPath, registration: RegistrationRef) -> Attention<'a> {
    Attention {
        kind: AttentionKind::FileRemoved {
            path: path.clone(),
            registration: registration.clone(),
        },
        next: removal(registration, path),
    }
}

/// A unit in the home that no registration holds.
fn new_unit<'a>(path: IntentPath) -> Attention<'a> {
    Attention {
        kind: AttentionKind::New { path },
        next: Steps::sequence(vec![CallStep::Register.into()]),
    }
}

/// What a unit deleted from the home calls for: registering the removal, or bringing the unit
/// back from `registration`, which holds it.
fn removal(registration: impl Into<RegistrationRef>, path: IntentPath) -> Steps {
    Steps {
        first: vec![CallStep::RegisterRemoval.into()],
        alternative: Some(vec![
            CallStep::Restore(RewindArguments::path(registration, path)).into(),
        ]),
    }
}

/// What a plugin directory's difference from the registered layer calls for; `latest` as in
/// [`home`].
fn plugin_home<'a>(
    name: &PluginName,
    plugin: &'a PluginUnit,
    latest: Option<RegistrationId>,
    out: &mut Vec<Attention<'a>>,
) {
    let Some(directory) = &plugin.home else {
        return;
    };
    let path = IntentPath::Plugin(name.clone());
    match (&directory.code, &plugin.registered, latest) {
        (HomeComparison::Removed, Some(registered), Some(_)) => {
            if let Some(code) = &registered.plugin.code {
                out.push(Attention {
                    kind: AttentionKind::Removed {
                        path: path.clone(),
                        registration: code.registration(),
                        factory: registered.plugin.factory.is_some(),
                        running: plugin.running.as_ref().is_some_and(|status| {
                            matches!(status.running, Running::Serving { .. })
                        }),
                    },
                    next: removal(code.registration(), path),
                });
            }
        }
        (HomeComparison::Changed | HomeComparison::Unbuilt, None, Some(_)) => {
            out.push(new_unit(path));
        }
        (comparison, _, _) => home(path, comparison, latest.map(Into::into), out),
    }
}

/// A name this host reserves that no registration has chosen, with no directory to take it
/// over: registering the home chooses this host's factory code for it.
fn unregistered_factory<'a>(name: &PluginName, plugin: &PluginUnit, out: &mut Vec<Attention<'a>>) {
    let reserved = plugin
        .registered
        .as_ref()
        .is_some_and(|unit| unit.plugin.unregistered_factory());
    let directory = plugin
        .home
        .as_ref()
        .is_some_and(|home| home.code != HomeComparison::Absent);
    if reserved && !directory {
        out.push(Attention {
            kind: AttentionKind::FactoryUnregistered {
                path: IntentPath::Plugin(name.clone()),
            },
            next: Steps::sequence(vec![CallStep::Register.into()]),
        });
    }
}

/// What the difference between the home and the registered layer calls for.
///
/// `latest` is the latest registration when the registered layer reflects it. Only then is a
/// difference an unregistered change; an entry that cannot be read is reported either way.
fn home<'a>(
    path: IntentPath,
    comparison: &'a HomeComparison,
    latest: Option<RegistrationRef>,
    out: &mut Vec<Attention<'a>>,
) {
    let review = || -> Step {
        CallStep::Review(HistoryQuery::Compare {
            from: None,
            to: HistoryPoint::Home,
        })
        .into()
    };
    let (kind, next) = match (comparison, latest) {
        (HomeComparison::Changed, Some(latest)) => (
            AttentionKind::Unregistered {
                path: path.clone(),
                registration: latest.clone(),
            },
            Steps {
                first: vec![review(), CallStep::Register.into()],
                alternative: Some(vec![
                    CallStep::Discard(RewindArguments::path(latest, path)).into(),
                ]),
            },
        ),
        (HomeComparison::Unbuilt, Some(latest)) => (
            AttentionKind::Unbuilt {
                path,
                registration: latest,
            },
            Steps::sequence(vec![review(), CallStep::Register.into()]),
        ),
        (HomeComparison::Unreadable(error), _) => (
            AttentionKind::Unreadable { path, error },
            fix_then_recheck(&error.path),
        ),
        (HomeComparison::Changed | HomeComparison::Unbuilt, None)
        | (
            HomeComparison::Same
            | HomeComparison::TextOnly
            | HomeComparison::Removed
            | HomeComparison::Absent,
            _,
        ) => return,
    };
    out.push(Attention { kind, next });
}

/// The situation of a node that has followed through the latest registration and runs another
/// configuration than the registered one: something moved it there.
fn configuration_diverged<'a>(
    config: &'a crate::development::ConfigurationUnit,
    out: &mut Vec<Attention<'a>>,
) {
    if config.running == config.registered {
        return;
    }
    out.push(Attention {
        kind: AttentionKind::ConfigurationDiverged {
            running: config.running,
            registered: config.registered,
        },
        next: Steps {
            first: vec![compare(Some(config.running), config.registered)],
            alternative: Some(vec![
                CallStep::KeepRunning(RewindArguments::path(
                    config.running,
                    IntentPath::Configuration,
                ))
                .into(),
                CallStep::Register.into(),
            ]),
        },
    });
}

/// The situations of the configuration that runs, wherever the node stands: what it cannot
/// interpret, and each use it cannot serve.
fn configuration<'a>(
    config: &'a crate::development::ConfigurationUnit,
    out: &mut Vec<Attention<'a>>,
) {
    for error in &config.invalid {
        out.push(Attention {
            kind: AttentionKind::InvalidTable { error },
            next: Steps::sequence(vec![
                Step::Fix(FixTarget::Table {
                    name: error.table.clone(),
                }),
                CallStep::Register.into(),
            ]),
        });
    }
    // A use of a plugin that cannot run is reported once, with the plugin.
    for usage in &config.unavailable_uses {
        if usage
            .causes
            .iter()
            .all(|cause| matches!(cause, Cause::PluginUnavailable { .. }))
        {
            continue;
        }
        out.push(Attention {
            kind: AttentionKind::UnservedUse { usage },
            next: repairs(&usage.causes),
        });
    }
}

/// Each secret this node reads and cannot open, once, with what reads it; what reads it raises
/// no situation of its own for that.
fn secrets<'a>(secrets: &'a super::Secrets, out: &mut Vec<Attention<'a>>) {
    for secret in &secrets.missing {
        out.push(Attention {
            kind: AttentionKind::SecretMissing { secret },
            next: Steps::sequence(vec![Step::AskOwner(OwnerAction::Secret {
                name: secret.name.clone(),
            })]),
        });
    }
}

pub(super) fn execution<'a>(
    node: &'a enco_kernel::Status,
    links: &BTreeMap<NodeId, LinkStanding>,
    out: &mut Vec<Attention<'a>>,
) {
    if node.safe_mode {
        out.push(Attention {
            kind: AttentionKind::SafeMode,
            next: Steps::sequence(vec![
                Step::Fix(FixTarget::RecoveryTools),
                Step::AskOwner(OwnerAction::DisableSafeMode),
            ]),
        });
    }
    if let Some(unavailable) = crate::store::unavailable(&node.seat, links) {
        out.push(Attention {
            next: Steps::sequence(vec![Step::AskOwner(control_plane_action(&unavailable))]),
            kind: AttentionKind::ControlPlaneUnavailable {
                applied: node.control_plane.applied,
                unavailable,
            },
        });
    }
    if let Some(reason) = &node.scheduler_stopped {
        out.push(Attention {
            kind: AttentionKind::SchedulerStopped { reason },
            next: Steps::sequence(vec![Step::AskOwner(OwnerAction::Restart)]),
        });
    }
    for session in &node.sessions {
        if let Some(reason) = &session.stopped {
            out.push(Attention {
                kind: AttentionKind::SessionStopped {
                    name: &session.session.name,
                    reason,
                },
                next: Steps::sequence(vec![Step::AskOwner(OwnerAction::Restart)]),
            });
        }
    }
}

/// What repairs `causes` that keep something this node runs from serving, then what has the
/// node try again.
pub(super) fn repairs(causes: &[Cause]) -> Steps {
    Steps::sequence(Repair::all(causes.iter().map(|cause| repair(&cause.part()))).then_tried())
}

pub(super) fn fix_source(name: &PluginName) -> Vec<Step> {
    vec![
        Step::Fix(FixTarget::Source { name: name.clone() }),
        CallStep::Register.into(),
    ]
}

fn fix_then_recheck(path: &std::path::Path) -> Steps {
    Steps::sequence(vec![
        Step::Fix(FixTarget::Entry {
            path: path.to_owned(),
        }),
        CallStep::Recheck.into(),
    ])
}

pub(super) fn compare(from: Option<RegistrationId>, to: RegistrationId) -> Step {
    CallStep::Compare(HistoryQuery::Compare {
        from: from.map(|from| HistoryPoint::Registration(from.into())),
        to: HistoryPoint::Registration(to.into()),
    })
    .into()
}
