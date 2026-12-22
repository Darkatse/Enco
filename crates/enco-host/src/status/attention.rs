//! Derives the situations that need attention from one complete status, with next steps for each.
//!
//! `runs` gives the situations of what the node runs, which are also what it says of itself to
//! another node; the ones about one plugin come from `runtime`. This module adds those of the
//! home, of the node's execution and of what its record declares that it does not serve,
//! `removals` those that removed nodes left in the Space, and `others` those in what the other
//! nodes said of themselves. Nothing here writes text; the renderer does.
use super::{
    Attention, AttentionKind, CallStep, FixTarget, Node, OwnerAction, Repair, Status, Step, Steps,
    control_plane_action,
    next::{content_repair, registry_repair},
    repair,
};
use crate::{
    development::{FollowFailure, HistoryPoint, HistoryQuery, HomeState, Meaning, PluginUnit},
    link::NotServed,
};
use enco_core::{IntentPath, PluginName, RegistrationId, RegistrationRef, SessionName};
use enco_kernel::{Cause, Running, Unavailable};

mod others;
mod removals;
mod runs;
mod runtime;
pub(crate) use runs::Runs;

pub(super) fn attention(status: &Status) -> Vec<Attention<'_>> {
    let runs = Runs::of_status(status);
    let mut out = Vec::new();
    out.extend(behind(&runs));
    out.extend(runs.situations());
    home_situations(status, &mut out);
    execution(&status.node.execution, status.node.unavailable(), &mut out);
    unserved(&status.node, &mut out);
    removals::left(status, &mut out);
    others::said(&status.node, &mut out);
    out
}

/// The situations of what this node's record declares and this node does not serve.
fn unserved<'a>(node: &'a Node, out: &mut Vec<Attention<'a>>) {
    let restart = || Steps::sequence(vec![Step::AskOwner(OwnerAction::Restart)]);
    let unserved = &node.unserved;
    if !unserved.unbound_ports.is_empty() {
        out.push(Attention {
            kind: AttentionKind::PortsUnbound {
                ports: &unserved.unbound_ports,
            },
            next: restart(),
        });
    }
    let members = &node.execution.control_plane.members;
    let own = members
        .iter()
        .find(|member| member.node == node.execution.node);
    let relay = own.and_then(|member| member.relay.as_ref());
    if let (Some(relay), Some(why)) = (relay, &unserved.relay) {
        let next = match why {
            NotServed::Key { .. } => Steps::sequence(vec![Step::AskOwner(OwnerAction::SetRelay {
                url: relay.url.clone(),
            })]),
            NotServed::Listen { .. } => restart(),
        };
        out.push(Attention {
            kind: AttentionKind::RelayNotServed {
                url: &relay.url,
                why,
            },
            next,
        });
    }
}

/// How a scope's sampled registered layer stands when the home is compared against it.
enum ScopeLayer {
    /// A registration was accepted after the registered layer was sampled, so drafts cannot be
    /// told from what was just registered.
    Stale,
    /// The registered layer is current; `latest` is the scope's latest registration, if it has
    /// registered any.
    Current { latest: Option<RegistrationRef> },
}

/// The situations of what the home holds beside what is registered.
fn home_situations<'a>(status: &'a Status, out: &mut Vec<Attention<'a>>) {
    let facts = &status.development;
    let space = space_layer(status);
    // The node registers its own intent by itself, so its registered layer is never behind.
    let node = ScopeLayer::Current {
        latest: facts.node_registration.clone().map(Into::into),
    };
    // No registration removes `config.toml`: a missing file is unusable, never a removal.
    home(
        IntentPath::Configuration,
        &facts.configuration.home,
        &space,
        out,
    );
    if let Some(error) = &facts.plugins_unreadable {
        out.push(Attention {
            kind: AttentionKind::PluginsUnreadable { error },
            next: fix_then_recheck(&error.path),
        });
    }
    for (name, plugin) in &facts.plugins {
        plugin_home(name, plugin, &space, out);
        unregistered_factory(name, plugin, facts.plugins_unreadable.is_some(), out);
    }
    if let Some(error) = &facts.profiles_unreadable {
        out.push(Attention {
            kind: AttentionKind::ProfilesUnreadable { error },
            next: fix_then_recheck(&error.path),
        });
    }
    for (file, unit) in &facts.instructions {
        if let Some(state) = &unit.home {
            file_home(
                IntentPath::Instructions(file.clone()),
                state,
                unit.registered.map(Into::into),
                &space,
                out,
            );
        }
    }
    for (unit, layers) in &facts.node {
        file_home(
            IntentPath::Node(*unit),
            &layers.home,
            layers.registered.clone().map(Into::into),
            &node,
            out,
        );
    }
}

/// How the Space's sampled registered layer stands against the control plane.
///
/// The home is compared with the registered layer, which is read a moment before the control
/// plane is. When a registration was accepted in between, what the home holds beyond that
/// layer may be registered already: the comparison then says nothing about what is
/// unregistered.
fn space_layer(status: &Status) -> ScopeLayer {
    let at = status.development.registration;
    if status.node.execution.control_plane.registration == Some(at) {
        ScopeLayer::Current {
            latest: Some(at.into()),
        }
    } else {
        ScopeLayer::Stale
    }
}

/// The situation of a node that stays behind the latest registration.
///
/// What repairs the reason is what repairs it for a registration that meets it.
fn behind<'a>(runs: &Runs<'a>) -> Option<Attention<'a>> {
    let behind = runs.stays_behind()?;
    Some(Attention {
        kind: AttentionKind::Behind {
            registration: runs.followed,
            latest: behind.latest,
            reason: &behind.reason,
        },
        next: Steps::sequence(registry_repair(&behind.reason).then_tried()),
    })
}

/// What the state in the home of a single-file unit that can be removed calls for: a file of
/// standing instructions, or a unit of the node's own intent.
///
/// `registered` is the registration that last gave the file its content, when one holds it now.
fn file_home<'a>(
    path: IntentPath,
    state: &'a HomeState,
    registered: Option<RegistrationRef>,
    layer: &ScopeLayer,
    out: &mut Vec<Attention<'a>>,
) {
    match (state, registered, layer) {
        (HomeState::Removed, Some(registration), ScopeLayer::Current { .. }) => {
            out.push(Attention {
                kind: AttentionKind::FileRemoved {
                    path: path.clone(),
                    registration: registration.clone(),
                },
                next: removal(registration, path),
            });
        }
        _ => home(path, state, layer, out),
    }
}

/// What a unit deleted from the home calls for: registering the removal, or bringing the unit
/// back from `registration`, which holds it.
fn removal(registration: impl Into<RegistrationRef>, path: IntentPath) -> Steps {
    Steps {
        first: vec![CallStep::RegisterRemoval.into()],
        alternative: Some(vec![
            CallStep::Restore {
                registration: registration.into(),
                paths: vec![path],
            }
            .into(),
        ]),
    }
}

/// What a plugin directory's state in the home calls for.
fn plugin_home<'a>(
    name: &PluginName,
    plugin: &'a PluginUnit,
    layer: &ScopeLayer,
    out: &mut Vec<Attention<'a>>,
) {
    let Some(state) = &plugin.home.code else {
        return;
    };
    let path = IntentPath::Plugin(name.clone());
    match (state, &plugin.registered, layer) {
        (HomeState::Removed, Some(registered), ScopeLayer::Current { .. }) => {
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
        _ => home(path, state, layer, out),
    }
}

/// A name this host reserves that no registration has chosen, with no directory to take it
/// over: registering the home chooses this host's factory code for it.
fn unregistered_factory<'a>(
    name: &PluginName,
    plugin: &PluginUnit,
    plugins_unreadable: bool,
    out: &mut Vec<Attention<'a>>,
) {
    let reserved = plugin
        .registered
        .as_ref()
        .is_some_and(|unit| unit.plugin.unregistered_factory());
    if reserved && plugin.home.code.is_none() && !plugins_unreadable {
        out.push(Attention {
            kind: AttentionKind::FactoryUnregistered {
                path: IntentPath::Plugin(name.clone()),
            },
            next: Steps::sequence(vec![CallStep::Register.into()]),
        });
    }
}

/// What a unit's state in the home calls for, apart from a removal, whose situation differs
/// between a single file and a plugin directory.
///
/// Only while `layer` is current is a draft known to be unregistered; an entry that cannot be
/// used is reported either way.
fn home<'a>(
    path: IntentPath,
    state: &'a HomeState,
    layer: &ScopeLayer,
    out: &mut Vec<Attention<'a>>,
) {
    let discard = |registration: &RegistrationRef, path: IntentPath| -> Step {
        CallStep::Discard {
            registration: registration.clone(),
            paths: vec![path],
        }
        .into()
    };
    let (kind, next) = match (state, layer) {
        (HomeState::Unusable(error), _) => (
            AttentionKind::Unusable { path, error },
            fix_then_recheck(&error.path),
        ),
        (HomeState::Added, ScopeLayer::Current { .. }) => (
            AttentionKind::New { path },
            Steps::sequence(vec![CallStep::Register.into()]),
        ),
        (
            HomeState::Modified {
                meaning: Meaning::Different,
            },
            ScopeLayer::Current {
                latest: Some(latest),
            },
        ) => (
            AttentionKind::Unregistered {
                path: path.clone(),
                registration: latest.clone(),
            },
            Steps {
                first: vec![CallStep::Review.into(), CallStep::Register.into()],
                alternative: Some(vec![discard(latest, path)]),
            },
        ),
        (
            HomeState::Modified {
                meaning: Meaning::Unknown,
            },
            ScopeLayer::Current {
                latest: Some(latest),
            },
        ) => (
            AttentionKind::Unbuilt {
                path,
                registration: latest.clone(),
            },
            Steps::sequence(vec![CallStep::Review.into(), CallStep::Register.into()]),
        ),
        (
            HomeState::Behind {
                failed: Some(failed),
            },
            ScopeLayer::Current {
                latest: Some(latest),
            },
        ) => (
            AttentionKind::HomeBehind {
                path,
                registration: latest.clone(),
                failed,
            },
            unfollowed(failed),
        ),
        (
            HomeState::Conflicted { changed_by },
            ScopeLayer::Current {
                latest: Some(latest),
            },
        ) => (
            AttentionKind::Conflicted {
                path: path.clone(),
                changed_by,
            },
            Steps::sequence(vec![CallStep::Review.into(), discard(latest, path)]),
        ),
        (HomeState::Added, ScopeLayer::Stale)
        // A scope that has registered nothing holds no unit for the home to differ from.
        | (
            HomeState::Modified {
                meaning: Meaning::Different | Meaning::Unknown,
            }
            | HomeState::Behind { failed: Some(_) }
            | HomeState::Conflicted { .. },
            ScopeLayer::Stale | ScopeLayer::Current { latest: None },
        )
        // A unit that nothing kept from following is written by the next pass.
        | (
            HomeState::Registered
            | HomeState::Behind { failed: None }
            | HomeState::Modified {
                meaning: Meaning::Same,
            }
            | HomeState::Removed,
            _,
        ) => return,
    };
    out.push(Attention { kind, next });
}

/// What gets a unit written that home following could not write.
///
/// An apply has the home follow again before it reads the home, so a repair that a try can
/// follow ends with one.
fn unfollowed(failed: &FollowFailure) -> Steps {
    let again = |fix| Steps::sequence(vec![Step::Fix(fix), CallStep::CatchUp.into()]);
    match failed {
        FollowFailure::Content { cause } => Steps::sequence(content_repair(cause).then_tried()),
        FollowFailure::Entry { error } => again(FixTarget::Entry {
            path: error.path.clone(),
        }),
        FollowFailure::Conflicts { .. } => again(FixTarget::IgnoredEntries),
    }
}

/// A situation in the kernel's execution facts or in how this node's link stands.
///
/// Both [`Status::attention`] and a private channel's `/status` read these, so neither drifts or
/// needs a catch-all branch.
pub(super) enum ExecutionSituation<'a> {
    SafeMode,
    ControlPlaneUnavailable {
        applied: u64,
        unavailable: Unavailable,
    },
    SchedulerStopped {
        reason: &'a str,
    },
    SessionStopped {
        name: &'a SessionName,
        reason: &'a str,
    },
}

/// The situations in `node` and its control-plane availability that need attention now.
pub(super) fn execution_situations<'a>(
    node: &'a enco_kernel::Status,
    unavailable: Option<&Unavailable>,
) -> Vec<ExecutionSituation<'a>> {
    let mut out = Vec::new();
    if node.safe_mode {
        out.push(ExecutionSituation::SafeMode);
    }
    if let Some(unavailable) = unavailable {
        out.push(ExecutionSituation::ControlPlaneUnavailable {
            applied: node.control_plane.applied,
            unavailable: unavailable.clone(),
        });
    }
    if let Some(reason) = &node.scheduler_stopped {
        out.push(ExecutionSituation::SchedulerStopped { reason });
    }
    for session in &node.sessions {
        if let Some(reason) = &session.stopped {
            out.push(ExecutionSituation::SessionStopped {
                name: &session.session.name,
                reason,
            });
        }
    }
    out
}

pub(super) fn execution<'a>(
    node: &'a enco_kernel::Status,
    unavailable: Option<&Unavailable>,
    out: &mut Vec<Attention<'a>>,
) {
    for situation in execution_situations(node, unavailable) {
        let attention = match situation {
            ExecutionSituation::SafeMode => Attention {
                kind: AttentionKind::SafeMode,
                next: Steps::sequence(vec![
                    Step::Fix(FixTarget::RecoveryTools),
                    Step::AskOwner(OwnerAction::DisableSafeMode),
                ]),
            },
            ExecutionSituation::ControlPlaneUnavailable {
                applied,
                unavailable,
            } => Attention {
                next: Steps::sequence(vec![Step::AskOwner(control_plane_action(&unavailable))]),
                kind: AttentionKind::ControlPlaneUnavailable {
                    applied,
                    unavailable,
                },
            },
            ExecutionSituation::SchedulerStopped { reason } => Attention {
                kind: AttentionKind::SchedulerStopped { reason },
                next: Steps::sequence(vec![Step::AskOwner(OwnerAction::Restart)]),
            },
            ExecutionSituation::SessionStopped { name, reason } => Attention {
                kind: AttentionKind::SessionStopped { name, reason },
                next: Steps::sequence(vec![Step::AskOwner(OwnerAction::Restart)]),
            },
        };
        out.push(attention);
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
