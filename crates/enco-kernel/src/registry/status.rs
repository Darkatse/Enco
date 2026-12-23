use super::*;

/// The bounded registration history shown with current state.
pub const RECENT_REGISTRATIONS: usize = 5;

/// What runs for one plugin, and how that differs from its registered intent.
#[derive(serde::Serialize)]
pub struct PluginStatus {
    /// Immutable plugin identity.
    pub id: PluginId,
    /// Its registered name, or the name it runs under after a registration removed it.
    pub name: PluginName,
    /// What runs now.
    pub running: Running,
    /// Retained code to roll back to, before this host's factory code.
    pub rollback_target: Option<PluginActivation>,
    /// Summary of the selected component.
    pub summary: Option<String>,
    /// Configured users of the running name.
    pub users: Vec<String>,
    /// How what runs stands against the registered intent.
    pub standing: Standing,
}

/// The running layer of one plugin.
#[derive(serde::Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Running {
    /// Nothing runs under a name.
    Stopped,
    /// This host serves the selected code.
    Serving {
        /// Routing name.
        name: PluginName,
        /// The selected code and how it stands here.
        activation: Activation,
    },
    /// Code is selected, but this host cannot serve it.
    Unavailable {
        /// Routing name.
        name: PluginName,
        /// The selected code and how it stands here.
        activation: Activation,
        /// Why this host cannot serve it.
        causes: Vec<Cause>,
    },
}

impl Running {
    /// The routing name, absent when nothing runs.
    pub fn name(&self) -> Option<&PluginName> {
        match self {
            Self::Serving { name, .. } | Self::Unavailable { name, .. } => Some(name),
            Self::Stopped => None,
        }
    }

    /// The selected code, whether or not this host can serve it.
    pub fn activation(&self) -> Option<&Activation> {
        match self {
            Self::Serving { activation, .. } | Self::Unavailable { activation, .. } => {
                Some(activation)
            }
            Self::Stopped => None,
        }
    }
}

/// How the running layer of one plugin stands against its registered layer.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "standing", rename_all = "snake_case")]
pub enum Standing {
    /// No difference is listed when what runs agrees, or when nothing runs.
    Registered {
        /// The layers that differ.
        differences: Vec<Difference>,
    },
    /// A registration removed the plugin, and mechanical recovery still runs it.
    Removed {
        /// Registration that removed it.
        by: RegistrationId,
    },
}

/// One layer in which a registered plugin runs otherwise than registered.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Difference {
    /// The plugin runs under a name from an earlier registration.
    Name {
        /// Routing name.
        running: PluginName,
    },
    /// The running code differs from the registered code.
    Code,
    /// The running settings differ from the registered settings.
    Settings,
}

/// Plugin and configuration facts sampled under the registry's lock, so they agree.
pub struct RegistryStatus {
    /// The same narrow accepted-intent query used to prepare registrations.
    pub registered: RegisteredIntent,
    /// What this node's own registrations leave registered.
    pub node: RegisteredNodeIntent,
    /// Plugins that run or are registered.
    pub plugins: Vec<PluginStatus>,
    /// Current configuration and its validity.
    pub config: ConfigStatus,
    /// Recent registrations of both scopes, from the same locked observation as the current
    /// references.
    pub recent_registrations: Vec<RegistrationDetails>,
    /// Whether the history holds registrations older than the recent ones.
    pub earlier_registrations: bool,
    /// The registration this node has followed through, by which it runs; the registered
    /// layer is the latest accepted, which may be a later one.
    pub followed: RegistrationId,
    /// Why this node stays on the registration it has followed through while a later one is
    /// accepted; none once it has followed through the latest.
    ///
    /// [`Registry::catch_up`] says when the node tries again.
    pub behind: Option<Behind>,
    /// Why the last alignment declined to move plugins that run another host's factory code
    /// to this host's; none when nothing was declined.
    pub declined_alignment: Option<DeclinedAlignment>,
    /// The view these facts were sampled with.
    pub view: Arc<View>,
}

/// Configuration is one intent document; a rollback changes only its active reference.
#[derive(serde::Serialize)]
pub struct ConfigStatus {
    /// Registration of the running configuration.
    pub running: RegistrationId,
    /// Registration of the configuration the latest registrations selected.
    pub registered: RegistrationId,
    /// Host tables which the current host cannot interpret.
    pub invalid: Vec<SettingsError>,
    /// Uses which cannot currently be served.
    pub unavailable_uses: Vec<UnservedUse>,
    /// Entries of the registered configuration that name nodes which are not members of the
    /// Space; those in tables this host cannot interpret are left out.
    pub unknown_nodes: Vec<UnknownNodes>,
}

/// An entry of the configuration whose `nodes` name nodes that are not members of the Space.
///
/// They were members when the configuration was registered, and were removed since.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct UnknownNodes {
    /// The entry's table, such as `endpoint.local` or `channel.telegram`.
    pub table: String,
    /// The names that are no member's, in the entry's order.
    pub nodes: Vec<NodeName>,
}

/// One current configured use that cannot be served by the selected exports.
#[derive(serde::Serialize)]
pub struct UnservedUse {
    /// Configured consumer, such as `memory.embedding`.
    pub user: String,
    /// Configuration entry named by that consumer.
    pub target: ConfigEntry,
    /// Why the selected exports cannot serve it.
    pub causes: Vec<Cause>,
}

impl Registry {
    /// Inspect facts, never infer which sequence of recovery actions produced them.
    ///
    /// The registered layer is read as the control plane holds it now; nothing is followed.
    pub async fn status(&self) -> Result<RegistryStatus, RegistryError> {
        let state = self.read().await?;
        let view = self.view();
        let followed = state
            .followed_through()
            .ok_or(RegistryError::NoRegistrations)?;
        let registered = state.registered_intent(&self.deps.factory, state.latest())?;
        let registered_config = &registered.accepted()?.configuration;
        let unavailable_uses: Vec<_> = view
            .config
            .uses
            .iter()
            .filter_map(|usage| {
                view.exports
                    .check_use(usage)
                    .err()
                    .map(|causes| UnservedUse {
                        user: usage.user.clone(),
                        target: usage.entry(),
                        causes,
                    })
            })
            .collect();
        let plugins = state
            .node
            .plugins
            .values()
            .filter(|plugin| {
                state.running_name(plugin.id).is_some()
                    || registered.plugin_by_id(plugin.id).is_some()
            })
            .map(|plugin| plugin_status(&state, &view, plugin, registered.plugin_by_id(plugin.id)))
            .collect::<Result<_, _>>()?;
        let mut recent_registrations =
            state.listed(None, RECENT_REGISTRATIONS + 1, &self.deps.owners)?;
        let earlier_registrations = recent_registrations.len() > RECENT_REGISTRATIONS;
        recent_registrations.truncate(RECENT_REGISTRATIONS);
        let node = state.node_intent(state.node_history.latest());
        let behind = state.behind.clone();
        let declined_alignment = state.declined.clone();
        drop(state);
        let control = self.deps.store.control_plane().await?;
        let config = ConfigStatus {
            running: view.config.registration,
            registered: registered_config.registration,
            invalid: view.config.invalid.clone(),
            unavailable_uses,
            unknown_nodes: configuration::naming_unknown_nodes(
                &self.deps,
                &registered_config.content,
                &control.members,
            ),
        };
        let names = details::node_names(control);
        let registered = registered.named(&names)?;
        let recent_registrations = recent_registrations
            .into_iter()
            .map(|entry| entry.named(&names))
            .collect::<Result<_, _>>()?;
        Ok(RegistryStatus {
            registered,
            node,
            plugins,
            config,
            recent_registrations,
            earlier_registrations,
            followed,
            behind,
            declined_alignment,
            view,
        })
    }
}

fn plugin_status(
    state: &State,
    view: &View,
    plugin: &PluginRecord,
    registered: Option<(&PluginName, &RegisteredPlugin)>,
) -> Result<PluginStatus, RegistryError> {
    // A running name implies active code.
    let running = match plugin.active.zip(state.running_name(plugin.id)) {
        None => Running::Stopped,
        Some((reference, name)) => {
            let activation = state.activation(plugin.id, reference)?;
            match view.exports.loaded(name) {
                Some(Ok(_)) => Running::Serving {
                    name: name.clone(),
                    activation,
                },
                Some(Err(causes)) => Running::Unavailable {
                    name: name.clone(),
                    activation,
                    causes: causes.to_vec(),
                },
                None => {
                    return Err(RegistryError::Intent(format!(
                        "running plugin {name} has no published route"
                    )));
                }
            }
        }
    };
    let name = registered
        .map(|(name, _)| name)
        .or_else(|| running.name())
        .cloned()
        .ok_or_else(|| {
            RegistryError::Intent(format!(
                "plugin {} neither runs nor is registered",
                plugin.id
            ))
        })?;
    let standing = match registered {
        Some((registered_name, registered)) => Standing::Registered {
            differences: match (&running, &registered.selected) {
                (
                    Running::Serving { name, activation }
                    | Running::Unavailable {
                        name, activation, ..
                    },
                    Some(selected),
                ) => differences(
                    (name, activation),
                    (registered_name, selected),
                    state.factory.get(&plugin.id).copied(),
                ),
                (Running::Serving { .. } | Running::Unavailable { .. }, None)
                | (Running::Stopped, _) => Vec::new(),
            },
        },
        None => {
            let by = state
                .history
                .named_by(plugin.id, state.latest())
                .ok_or_else(|| {
                    RegistryError::Intent(format!(
                        "running plugin {} is neither registered nor removed",
                        plugin.id
                    ))
                })?;
            Standing::Removed { by }
        }
    };
    Ok(PluginStatus {
        id: plugin.id,
        name,
        summary: running
            .activation()
            .and_then(|activation| {
                state.loaded.get(&CodeRef {
                    plugin: plugin.id,
                    code: activation.reference.code(),
                })
            })
            .map(|loaded| loaded.summary.clone()),
        users: running
            .name()
            .map_or_else(Vec::new, |name| admission::users(&view.config.uses, name)),
        rollback_target: plugin.rollback_target,
        standing,
        running,
    })
}

/// How what runs differs from what is registered; `factory` is this host's factory code for the
/// plugin.
///
/// Code that names bytes differs when other bytes run. Code that follows the host differs when
/// what runs is not this host's factory code, including when this host ships none.
fn differences(
    (running_name, running): (&PluginName, &Activation),
    (registered_name, selection): (&PluginName, &Selection),
    factory: Option<ContentHash>,
) -> Vec<Difference> {
    let mut differences = Vec::new();
    if running_name != registered_name {
        differences.push(Difference::Name {
            running: running_name.clone(),
        });
    }
    let code = match selection.source {
        CodeSource::Directory { directory, .. } => running.artifact != directory.artifact,
        CodeSource::Factory => factory.is_none() || running.reference.code().factory() != factory,
    };
    if code {
        differences.push(Difference::Code);
    }
    if running.settings != selection.settings {
        differences.push(Difference::Settings);
    }
    differences
}
