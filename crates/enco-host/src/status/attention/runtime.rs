//! What runs for one plugin: what cannot serve, and each difference from what is registered.
//!
//! The situations come from what the registry holds of the name, what runs under it and what
//! the latest registration holds for it, and from nothing of the home.
//!
//! A difference means that something moved this node's references only once the node has
//! followed through the latest registration, so the differences are told only then. A node
//! that stays behind runs otherwise than registered because it has not, which its one
//! situation says; of what it runs, only what cannot serve is told.
//!
//! Factory code in these situations is named by whether it is this host's, so each carries this
//! host's factory code for the plugin.
use super::{compare, fix_source, repairs};
use crate::development::{PluginLayers, RewindArguments};
use crate::status::{
    Attention, AttentionKind, CallStep, Divergence, FixTarget, GenerationFailure, OwnerAction,
    Step, Steps, StopCause,
};
use enco_core::{ContentHash, IntentPath, Origin, PluginActivation, PluginName, RegistrationId};
use enco_kernel::{
    Activation, Cause, CodeSource, DeclinedAlignment, Difference, RegisteredPlugin, Running,
    Selection, Standing,
};

/// The situations of what runs under `name`.
///
/// On a node that has followed through the latest registration, which `caught_up` says, they
/// are what cannot serve and each difference from what is registered; `declined` is the
/// alignment its last catch-up declined, which reports the plugins it names. On a node that
/// stays behind, they are only what cannot serve.
pub(super) fn plugin<'a>(
    name: &'a PluginName,
    layers: PluginLayers<'a>,
    caught_up: bool,
    declined: Option<&DeclinedAlignment>,
    out: &mut Vec<Attention<'a>>,
) {
    if caught_up {
        against_registered(name, layers, declined, out);
    } else {
        unserved(name, layers, out);
    }
}

/// The situation of what runs under `name` and cannot serve, wherever the node stands.
fn unserved<'a>(name: &'a PluginName, layers: PluginLayers<'a>, out: &mut Vec<Attention<'a>>) {
    let Some(Running::Unavailable {
        causes, activation, ..
    }) = layers.running.map(|status| &status.running)
    else {
        return;
    };
    // A secret that is not open is reported once, with the secret.
    let secrets = |cause: &Cause| matches!(cause, Cause::Secret { .. });
    if causes.iter().all(secrets) {
        return;
    }
    out.push(Attention {
        kind: AttentionKind::Stopped {
            path: IntentPath::Plugin(name.clone()),
            cause: StopCause::Unavailable {
                selected: activation.reference,
                causes,
            },
            factory: layers.factory(),
        },
        next: repairs(causes),
    });
}

/// The situations of what runs under `name` on a node that has followed through the latest
/// registration.
///
/// They are what cannot serve, and each difference from what is registered for it.
fn against_registered<'a>(
    name: &'a PluginName,
    layers: PluginLayers<'a>,
    declined: Option<&DeclinedAlignment>,
    out: &mut Vec<Attention<'a>>,
) {
    out.extend(not_shipped(name, layers));
    unserved(name, layers, out);
    let Some(status) = layers.running else {
        return;
    };
    let factory = layers.factory();
    match (&status.running, &status.standing, layers.registered) {
        // What cannot serve is told above, whatever is registered for it.
        (Running::Unavailable { .. }, _, _) => {}
        (Running::Serving { activation, .. }, Standing::Removed { by }, _) => {
            out.push(unregistered(name, activation, *by, factory));
        }
        (
            Running::Serving {
                name: running,
                activation,
            },
            Standing::Registered { differences },
            Some(registered),
        ) => match rolled_back(name, activation, registered, factory) {
            Some(attention) => out.push(attention),
            None => {
                let aligning = declined.is_some_and(|declined| declined.plugins.contains(running));
                let differences = differences
                    .iter()
                    .filter(|difference| !(aligning && **difference == Difference::Code));
                diverged(name, activation, differences, registered, factory, out);
            }
        },
        (Running::Stopped, Standing::Registered { .. }, Some(registered)) => {
            out.extend(stopped(name, registered, factory));
        }
        // A registered standing always comes with the registered layer, and a removed plugin
        // that does not run is not listed.
        (Running::Serving { .. } | Running::Stopped, Standing::Registered { .. }, None)
        | (Running::Stopped, Standing::Removed { .. }, _) => {}
    }
}

/// A plugin registered to follow the host, on a host that ships no factory code for it.
fn not_shipped<'a>(name: &PluginName, layers: PluginLayers<'_>) -> Option<Attention<'a>> {
    let selection = layers.registered?.selected.as_ref()?;
    if selection.here.is_some() {
        return None;
    }
    Some(Attention {
        kind: AttentionKind::FactoryNotShipped {
            path: IntentPath::Plugin(name.clone()),
            registration: selection.registration,
            running: layers
                .running
                .and_then(|status| status.running.activation())
                .map(|activation| activation.reference),
        },
        next: Steps::sequence(vec![Step::AskOwner(OwnerAction::ShipFactoryCode {
            name: name.clone(),
        })]),
    })
}

fn rolled_back<'a>(
    name: &PluginName,
    running: &'a Activation,
    plugin: &'a RegisteredPlugin,
    factory: Option<ContentHash>,
) -> Option<Attention<'a>> {
    let registered = plugin.selected.as_ref()?;
    let selected = registered.here?;
    if selected.code() == running.reference.code() {
        return None;
    }
    let current = running.reference;
    let cause = failure(registered, Some(running))?;
    let next = match cause {
        GenerationFailure::Code { .. } => Steps {
            first: fix_source(name),
            alternative: keep_running(name, running, plugin),
        },
        GenerationFailure::Factory { .. } => Steps {
            first: ask_about_factory(name),
            alternative: keep_running(name, running, plugin).or_else(|| Some(take_over(name))),
        },
        GenerationFailure::Settings { .. } => settings_steps(name, &current, &selected),
        // Returning the directory to the running source keeps the running code, not what
        // runs: the new settings stay in the home and go on trial with it.
        GenerationFailure::CodeAndSettings { .. } => Steps {
            first: compare_and_fix(
                &current,
                &selected,
                FixTarget::SourceOrSettings { name: name.clone() },
            ),
            alternative: return_to_running(name, running, plugin, |registration, path| {
                CallStep::Rewind(RewindArguments::path(registration, path))
            }),
        },
    };
    Some(Attention {
        kind: AttentionKind::RolledBack {
            path: IntentPath::Plugin(name.clone()),
            running: current,
            registered: selected,
            cause,
            factory,
        },
        next,
    })
}

fn diverged<'a>(
    name: &'a PluginName,
    running: &'a Activation,
    differences: impl Iterator<Item = &'a Difference>,
    registered: &'a RegisteredPlugin,
    factory: Option<ContentHash>,
    out: &mut Vec<Attention<'a>>,
) {
    let current = running.reference;
    // What the registered code is here; when this host ships no factory code it follows,
    // `not_shipped` reports it.
    let Some(selected) = registered
        .selected
        .as_ref()
        .and_then(|selected| selected.here)
    else {
        return;
    };
    for difference in differences {
        let (divergence, next) = match difference {
            Difference::Name { running: actual } => {
                // Only a registered name can differ from the running one; the host's own
                // unregistered factory names never do.
                let Some(registration) = registered.named_by else {
                    continue;
                };
                (
                    Divergence::Name {
                        running: actual,
                        registered: name,
                        registration,
                    },
                    Steps::sequence(vec![
                        CallStep::RecordName {
                            name: name.clone(),
                            to: actual.clone(),
                        }
                        .into(),
                    ]),
                )
            }
            Difference::Code => (
                Divergence::Code {
                    running: current,
                    registered: selected,
                },
                match keep_running(name, running, registered) {
                    Some(keep) => Steps {
                        first: keep,
                        alternative: Some(fix_source(name)),
                    },
                    None => Steps::sequence(fix_source(name)),
                },
            ),
            Difference::Settings => (
                Divergence::Settings {
                    running: current,
                    registered: selected,
                },
                settings_steps(name, &current, &selected),
            ),
        };
        out.push(Attention {
            kind: AttentionKind::Diverged {
                path: IntentPath::Plugin(name.clone()),
                divergence,
                factory,
            },
            next,
        });
    }
}

fn unregistered<'a>(
    name: &PluginName,
    running: &Activation,
    removed_by: RegistrationId,
    factory: Option<ContentHash>,
) -> Attention<'a> {
    let current = running.reference;
    let next = Steps::sequence(vec![compare(current.registration(), removed_by)]);
    Attention {
        kind: AttentionKind::Diverged {
            path: IntentPath::Plugin(name.clone()),
            divergence: Divergence::Unregistered {
                running: current,
                removed_by,
            },
            factory,
        },
        next,
    }
}

fn stopped<'a>(
    name: &PluginName,
    plugin: &'a RegisteredPlugin,
    factory: Option<ContentHash>,
) -> Option<Attention<'a>> {
    let registered = plugin.selected.as_ref()?;
    let selected = registered.here?;
    let path = IntentPath::Plugin(name.clone());
    let (cause, next) = match failure(registered, None) {
        Some(cause) => {
            let steps = match cause {
                GenerationFailure::Code { .. } => fix_source(name),
                GenerationFailure::Settings { .. } => vec![
                    Step::Fix(FixTarget::PluginSettings { name: name.clone() }),
                    CallStep::Register.into(),
                ],
                GenerationFailure::CodeAndSettings { .. } => vec![
                    Step::Fix(FixTarget::SourceOrSettings { name: name.clone() }),
                    CallStep::Register.into(),
                ],
                GenerationFailure::Factory { .. } => ask_about_factory(name),
            };
            (
                StopCause::Failed {
                    registered: selected,
                    cause,
                },
                Steps::sequence(steps),
            )
        }
        None => (
            StopCause::NotRunning {
                registered: selected,
            },
            Steps::sequence(fix_source(name)),
        ),
    };
    Some(Attention {
        kind: AttentionKind::Stopped {
            path,
            cause,
            factory,
        },
        next,
    })
}

/// Factory code that fails changes only with the host.
fn ask_about_factory(name: &PluginName) -> Vec<Step> {
    vec![Step::AskOwner(OwnerAction::FactoryCode {
        name: name.clone(),
    })]
}

/// Take this host's source for the plugin into the home, fix it, and register it.
fn take_over(name: &PluginName) -> Vec<Step> {
    let mut steps = vec![CallStep::TakeOver { name: name.clone() }.into()];
    steps.extend(fix_source(name));
    steps
}

/// Steps that keep what runs: return the plugin's directory to the source the running code
/// came from, then register.
fn keep_running(
    name: &PluginName,
    running: &Activation,
    registered: &RegisteredPlugin,
) -> Option<Vec<Step>> {
    return_to_running(name, running, registered, |registration, path| {
        CallStep::KeepRunning { registration, path }
    })
}

/// Steps that return the plugin's directory to the source the running code came from, then
/// register; `purpose` says what the return is for.
///
/// They need the running code to come from a registered source other than the one registered
/// now; rewinding to the registered source would register nothing.
fn return_to_running(
    name: &PluginName,
    running: &Activation,
    registered: &RegisteredPlugin,
    purpose: impl FnOnce(RegistrationId, IntentPath) -> CallStep,
) -> Option<Vec<Step>> {
    let CodeSource::Directory { registration, .. } = running.source else {
        return None;
    };
    if registered
        .code
        .as_ref()
        .is_some_and(|code| code.registration() == registration)
    {
        return None;
    }
    let directory = IntentPath::Plugin(name.clone());
    Some(vec![
        purpose(registration, directory).into(),
        CallStep::Register.into(),
    ])
}

/// Settings live in one table of `config.toml`; rewinding the whole file would change others.
fn settings_steps(
    name: &PluginName,
    running: &PluginActivation,
    registered: &PluginActivation,
) -> Steps {
    let settings = FixTarget::PluginSettings { name: name.clone() };
    Steps::sequence(compare_and_fix(running, registered, settings))
}

/// Compare what runs with what is registered, fix `target`, and register.
fn compare_and_fix(
    running: &PluginActivation,
    registered: &PluginActivation,
    target: FixTarget,
) -> Vec<Step> {
    let mut steps = Vec::new();
    if let Some(to) = registered.registration() {
        steps.push(compare(running.registration(), to));
    }
    steps.extend([Step::Fix(target), CallStep::Register.into()]);
    steps
}

/// A failure recorded on this node, attributed to what the failed generation introduced here.
///
/// A registered directory introduced code. New settings alone run with the plugin's
/// registered code, so what they introduced depends on `running`, what runs instead. When
/// that is the same bytes, they run with other settings, so the failure is the settings'.
/// When it is other bytes, or nothing runs, the registered code came with the settings, and
/// the two failed together.
///
/// Settings for the host's factory code failed as settings, with one exception: when what
/// runs instead is the same registration on another host's factory code, the settings run
/// there, and the failed code differs from it only in being this host's factory code.
fn failure<'a>(
    selected: &'a Selection,
    running: Option<&Activation>,
) -> Option<GenerationFailure<'a>> {
    let failure = selected.health.as_ref()?.failure()?;
    let realigned = running.zip(selected.here).is_some_and(|(running, here)| {
        let running = running.reference;
        running.registration() == here.registration()
            && running.code().factory().is_some()
            && running.code() != here.code()
    });
    // Factory code run as itself is never on trial, so a recorded failure has an origin.
    Some(match selected.origin.as_ref()? {
        Origin::Directory { .. } => GenerationFailure::Code { failure },
        Origin::Factory | Origin::FactorySettings if realigned => {
            GenerationFailure::Factory { failure }
        }
        Origin::Settings { based_on, artifact }
            if running.is_none_or(|running| running.artifact != *artifact) =>
        {
            GenerationFailure::CodeAndSettings {
                failure,
                code: *based_on,
            }
        }
        Origin::Settings { .. } | Origin::Factory | Origin::FactorySettings => {
            GenerationFailure::Settings { failure }
        }
    })
}
