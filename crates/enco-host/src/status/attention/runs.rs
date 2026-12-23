//! What a node runs beside what is registered for it: the situations its registry's facts give.
//!
//! A node's own status lists them, and they are what the node says of itself to another node
//! that asks. Both read them here, so the two never differ. Nothing here reads the home.
use super::{compare, repairs, runtime};
use crate::{
    development::{PluginLayers, by_name},
    status::{
        Attention, AttentionKind, CallStep, FixTarget, MissingSecret, OwnerAction, Secrets, Status,
        Step, Steps,
    },
};
use enco_core::{IntentPath, PluginName, RegistrationId, Scope};
use enco_kernel::{Behind, Cause, ConfigStatus, DeclinedAlignment, RegistryError, RegistryStatus};

/// What a node's registry holds of what the node runs beside what is registered for it.
pub(crate) struct Runs<'a> {
    /// The registration the node has followed through, by which it runs.
    pub followed: RegistrationId,
    /// The latest registration accepted, which the registered layer reflects.
    latest: RegistrationId,
    /// Why the node's latest try to move to what it would run by a later registration failed.
    behind: Option<&'a Behind>,
    /// The plugins the node's last catch-up declined to move to this host's factory code.
    declined: Option<&'a DeclinedAlignment>,
    /// Every plugin name, with what runs under it and what is registered for it.
    plugins: Vec<(&'a PluginName, PluginLayers<'a>)>,
    /// The configuration that runs, the registered one, and what of the running one the node's
    /// host cannot interpret or serve.
    configuration: &'a ConfigStatus,
    /// Each secret the node reads and cannot open.
    missing_secrets: &'a [MissingSecret],
}

impl<'a> Runs<'a> {
    /// What the node of `status` runs, as its status holds it.
    pub(super) fn of_status(status: &'a Status) -> Self {
        let facts = &status.development;
        let plugins = facts.plugins.iter();
        Self {
            followed: facts.followed,
            latest: facts.registration,
            behind: facts.behind.as_ref(),
            declined: facts.declined_alignment.as_ref(),
            plugins: plugins.map(|(name, unit)| (name, unit.layers())).collect(),
            configuration: &facts.configuration.registry,
            missing_secrets: &status.node.secrets.missing,
        }
    }

    /// What the node of `registry` runs; `secrets` are those read from the view of `registry`.
    ///
    /// Fails with [`RegistryError::NoRegistrations`] before the first registration.
    pub(crate) fn of_registry(
        registry: &'a RegistryStatus,
        secrets: &'a Secrets,
    ) -> Result<Self, RegistryError> {
        let running = registry.plugins.iter();
        let running = running.map(|running| (&running.name, running));
        let plugins = by_name(running, &registry.registered.plugins).into_iter();
        Ok(Self {
            followed: registry.followed,
            latest: registry.registered.accepted()?.id,
            behind: registry.behind.as_ref(),
            declined: registry.declined_alignment.as_ref(),
            plugins: plugins
                .map(|(name, (running, registered))| {
                    let layers = PluginLayers {
                        running,
                        registered,
                    };
                    (name, layers)
                })
                .collect(),
            configuration: &registry.config,
            missing_secrets: &secrets.missing,
        })
    }

    /// Whether the node has followed through the latest registration.
    ///
    /// A node that has not runs otherwise than registered for that reason, which its one
    /// situation says: a difference between the two is a situation only once it has.
    fn caught_up(&self) -> bool {
        self.followed == self.latest
    }

    /// Why the node stays on the registration it has followed through while a later one is
    /// accepted, when it does.
    ///
    /// A node is behind while registrations wait to be followed through; it stays behind, and
    /// needs attention, once a try to move to what it would then run has failed.
    pub(crate) fn stays_behind(&self) -> Option<&'a Behind> {
        self.behind.filter(|_| !self.caught_up())
    }

    /// Every other situation of what the node runs, each with its next steps on that node, in
    /// the order a status lists them.
    ///
    /// They are what cannot serve, the plugins kept on another host's factory code, the
    /// secrets the node reads and cannot open, and, on a node that has followed through the
    /// latest registration, each other difference from what is registered.
    pub(crate) fn situations(&self) -> Vec<Attention<'a>> {
        let caught_up = self.caught_up();
        let mut out = Vec::new();
        for &(name, layers) in &self.plugins {
            runtime::plugin(name, layers, caught_up, self.declined, &mut out);
        }
        if let Some(declined) = self.declined {
            out.push(Attention {
                kind: AttentionKind::AlignmentDeclined { declined },
                next: repairs(&declined.causes),
            });
        }
        out.extend(configuration_diverged(self.configuration, caught_up));
        configuration(self.configuration, &mut out);
        secrets(self.missing_secrets, &mut out);
        out
    }
}

/// The situation of a node that runs another configuration than the registered one because
/// something moved it there.
///
/// Only a node that has followed through the latest registration, which `caught_up` says, is
/// in it: one that stays behind runs another configuration because it has not followed, which
/// its one situation says.
fn configuration_diverged<'a>(config: &ConfigStatus, caught_up: bool) -> Option<Attention<'a>> {
    let (running, registered) = (config.running, config.registered);
    (caught_up && running != registered).then(|| Attention {
        kind: AttentionKind::ConfigurationDiverged {
            running,
            registered,
        },
        next: Steps {
            first: vec![compare(Some(running), registered)],
            alternative: Some(vec![
                CallStep::KeepRunning {
                    registration: running,
                    path: IntentPath::Configuration,
                }
                .into(),
                CallStep::Register.into(),
            ]),
        },
    })
}

/// The situations of the configuration that runs, wherever the node stands: what its host
/// cannot interpret, and each use it cannot serve.
fn configuration<'a>(config: &'a ConfigStatus, out: &mut Vec<Attention<'a>>) {
    for error in &config.invalid {
        out.push(Attention {
            kind: AttentionKind::InvalidTable { error },
            next: Steps::sequence(vec![
                Step::Fix(FixTarget::Table {
                    scope: Scope::Space,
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

/// Each secret the node reads and cannot open, once, with what reads it; what reads it raises
/// no situation of its own for that.
fn secrets<'a>(missing: &'a [MissingSecret], out: &mut Vec<Attention<'a>>) {
    for secret in missing {
        out.push(Attention {
            kind: AttentionKind::SecretMissing { secret },
            next: Steps::sequence(vec![Step::AskOwner(OwnerAction::Secret {
                name: secret.name.clone(),
            })]),
        });
    }
}
