//! The three layers of the home, sampled once: what runs, what is registered, and what the home
//! holds.
//!
//! The node's own intent has two layers: the node registers it by itself, so what is registered
//! is what its Rounds and processes read. Standing instructions go with the registration the
//! node has followed through, like everything else the Space registers.
//!
//! Deciding what needs attention and presenting it use the complete host status, in `status`.
use super::{
    Development, DevelopmentError, EntryError, Failed, HomeComparison, HomePlugin,
    InstructionsUnit, NodeUnitStatus, Operation,
};
use enco_core::{
    ContentHash, InstructionsFile, NodeRegistrationRef, NodeUnit, PluginName, RegistrationId,
};
use enco_kernel::{
    Behind, ConfigStatus, DeclinedAlignment, PluginStatus, RegisteredPlugin, RegistrationDetails,
    Registry, View,
};
use serde::{Serialize, Serializer};
use std::{collections::BTreeMap, sync::Arc};

/// The three layers of every plugin and of `config.toml`, observed once.
#[derive(Serialize)]
pub struct DevelopmentStatus {
    /// The latest registration accepted, which the registered layer reflects.
    pub registration: RegistrationId,
    /// The registration this node has followed through, by which it runs; an earlier one than
    /// `registration` while the node is behind.
    pub followed: RegistrationId,
    /// The latest registration of this node's own intent; none while it has registered none.
    pub node_registration: Option<NodeRegistrationRef>,
    /// Why this node stays on the registration it has followed through while a later one is
    /// accepted; none once it has followed through the latest.
    ///
    /// [`Registry::catch_up`] says when the node tries again. In JSON it is the reason's
    /// message.
    #[serde(serialize_with = "message")]
    pub behind: Option<Behind>,
    /// The plugins the last catch-up declined to move from another host's factory code to
    /// this host's, and why; none when nothing was declined.
    pub declined_alignment: Option<DeclinedAlignment>,
    /// Every plugin that runs, is registered, or has a directory.
    pub plugins: BTreeMap<PluginName, PluginUnit>,
    /// The three layers of `config.toml`.
    pub configuration: ConfigurationUnit,
    /// Every file of standing instructions that is registered or in the home.
    pub instructions: BTreeMap<InstructionsFile, InstructionsUnit>,
    /// Every unit of this node's own intent that is registered or in the home.
    pub node: BTreeMap<NodeUnit, NodeUnitStatus>,
    /// The latest registrations, newest first.
    pub recent_registrations: Vec<RegistrationDetails>,
    /// Whether the history holds registrations older than those.
    pub earlier_registrations: bool,
    /// Why the `plugins` directory cannot be listed; the home facts of plugins are then absent.
    pub plugins_unreadable: Option<EntryError>,
    /// Why the `profiles` directory cannot be listed; the home facts of profile instructions
    /// are then absent.
    pub profiles_unreadable: Option<EntryError>,
}

fn message<S: Serializer>(behind: &Option<Behind>, serializer: S) -> Result<S::Ok, S::Error> {
    behind
        .as_ref()
        .map(|behind| &behind.reason)
        .serialize(serializer)
}

/// The three layers of one plugin; a layer is absent when the plugin is not in it.
#[derive(Default, Serialize)]
pub struct PluginUnit {
    /// What runs under this name.
    pub running: Option<PluginStatus>,
    /// What the latest registration holds for this name.
    pub registered: Option<RegisteredUnit>,
    /// How the plugin's directory in the home compares with what is registered.
    pub home: Option<HomePlugin>,
}

impl PluginUnit {
    /// The two layers of the plugin that the registry holds, without the home.
    pub(crate) fn layers(&self) -> PluginLayers<'_> {
        PluginLayers {
            running: self.running.as_ref(),
            registered: self.registered.as_ref().map(|unit| &unit.plugin),
        }
    }

    /// This host's factory code for the plugin, absent when it ships none.
    pub fn factory(&self) -> Option<ContentHash> {
        self.layers().factory()
    }
}

/// What the registry holds of one plugin name: what runs under it, and what the latest
/// registration holds for it; a layer is absent when the name is not in it.
///
/// What a node runs beside what is registered is read from these alone, so a node can say it
/// of itself without reading its home.
#[derive(Clone, Copy)]
pub(crate) struct PluginLayers<'a> {
    /// What runs under the name.
    pub running: Option<&'a PluginStatus>,
    /// What the latest registration holds for the name.
    pub registered: Option<&'a RegisteredPlugin>,
}

impl PluginLayers<'_> {
    /// This host's factory code for the plugin, absent when it ships none.
    pub(crate) fn factory(&self) -> Option<ContentHash> {
        let factory = self.registered?.factory.as_ref()?;
        Some(factory.artifact)
    }
}

/// Every name that runs or is registered, with what each of the two layers holds for it.
///
/// The registry gives the layers apart, and they are joined by name here alone: a node's
/// status and what the node says of itself to another list the same plugins.
pub(crate) fn by_name<Name: Ord, Running, Registered>(
    running: impl IntoIterator<Item = (Name, Running)>,
    registered: impl IntoIterator<Item = (Name, Registered)>,
) -> BTreeMap<Name, (Option<Running>, Option<Registered>)> {
    let mut plugins: BTreeMap<Name, (Option<Running>, Option<Registered>)> = BTreeMap::new();
    for (name, running) in running {
        plugins.entry(name).or_default().0 = Some(running);
    }
    for (name, registered) in registered {
        plugins.entry(name).or_default().1 = Some(registered);
    }
    plugins
}

/// What the latest registration holds for one plugin.
#[derive(Serialize)]
pub struct RegisteredUnit {
    /// The registered name, identity and code choice.
    #[serde(flatten)]
    pub plugin: RegisteredPlugin,
    /// The registered code was built with another SDK than this host's, and no build here with
    /// this host's SDK gave the same bytes; the next registration rebuilds it.
    pub another_sdk: bool,
}

/// The three layers of `config.toml`.
#[derive(Serialize)]
pub struct ConfigurationUnit {
    /// What the registry holds of it; in JSON its fields sit beside `home`.
    ///
    /// They are the configuration that runs, which differs from the registered one after a
    /// rollback, the registered one, and what of the running one this host cannot interpret
    /// or serve.
    #[serde(flatten)]
    pub registry: ConfigStatus,
    /// How `config.toml` in the home compares with the registered configuration.
    pub home: HomeComparison,
}

impl Development {
    /// Inspect source and registry facts without building or changing either of them.
    ///
    /// Returns them with the view the registry's facts were sampled with, which the rest of a
    /// status page is read from.
    pub async fn status(
        &self,
        registry: &Registry,
    ) -> Result<(DevelopmentStatus, Arc<View>), Failed> {
        self.observe(registry)
            .await
            .map_err(|error| Operation::Status.failed(error))
    }

    async fn observe(
        &self,
        registry: &Registry,
    ) -> Result<(DevelopmentStatus, Arc<View>), DevelopmentError> {
        let baseline = registry.status().await?;
        let registration = baseline.registered.accepted()?.id;
        let read = self.read_home().await?;
        let home = self.compare(&read, &baseline.registered).await?;
        let read_here = &baseline.view.instructions;
        let instructions = read
            .instructions
            .compare(read_here, &baseline.registered.instructions);
        let profiles_unreadable = read.instructions.unlisted.clone();
        let node = read.node.compare(&baseline.node);
        let mut plugins: BTreeMap<PluginName, PluginUnit> = BTreeMap::new();
        let running = baseline.plugins.into_iter();
        let running = running.map(|running| (running.name.clone(), running));
        for (name, (running, registered)) in by_name(running, baseline.registered.plugins) {
            let registered = match registered {
                Some(plugin) => {
                    let another_sdk = match &plugin.code {
                        Some(code) => self.built_with_another_sdk(code).await?,
                        None => false,
                    };
                    Some(RegisteredUnit {
                        another_sdk,
                        plugin,
                    })
                }
                None => None,
            };
            let unit = PluginUnit {
                running,
                registered,
                home: None,
            };
            plugins.insert(name, unit);
        }
        let plugins_unreadable = match home.plugins {
            Ok(directories) => {
                for (name, directory) in directories {
                    plugins.entry(name).or_default().home = Some(directory);
                }
                None
            }
            Err(error) => Some(error),
        };
        let status = DevelopmentStatus {
            registration,
            followed: baseline.followed,
            node_registration: baseline.node.registration,
            node,
            behind: baseline.behind,
            declined_alignment: baseline.declined_alignment,
            plugins,
            configuration: ConfigurationUnit {
                registry: baseline.config,
                home: home.configuration,
            },
            instructions,
            recent_registrations: baseline.recent_registrations,
            earlier_registrations: baseline.earlier_registrations,
            plugins_unreadable,
            profiles_unreadable,
        };
        Ok((status, baseline.view))
    }
}
