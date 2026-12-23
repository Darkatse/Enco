//! The three layers of the home, sampled once: what runs, what is registered, and what the home
//! holds.
//!
//! The node's own intent has two layers: the node registers it by itself, so what is registered
//! is what its Rounds and processes read. Standing instructions go with the registration the
//! node has followed through, like everything else the Space registers.
//!
//! Deciding what needs attention and presenting it use the complete host status, in `status`.
use super::{
    Development, DevelopmentError, EntryError, Failed, HomePlugin, HomeState, InstructionsUnit,
    NodeUnitStatus, Operation,
    home::{JudgedSpace, PluginTables},
    node::HomeNode,
};
use enco_core::{
    ContentHash, Instructions, InstructionsFile, NodeRegistrationRef, NodeUnit, PluginName,
    RegistrationId,
};
use enco_kernel::{
    Behind, ConfigStatus, DeclinedAlignment, PluginStatus, RegisteredNodeIntent, RegisteredPlugin,
    RegisteredUnit, RegistrationDetails, Registry, View,
};
use serde::{Serialize, Serializer};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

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

/// The three layers of one plugin; `running` and `registered` are absent when the plugin is not
/// in them.
#[derive(Serialize)]
pub struct PluginUnit {
    /// What runs under this name.
    pub running: Option<PluginStatus>,
    /// What the latest registration holds for this name.
    pub registered: Option<RegisteredPluginUnit>,
    /// How the plugin's directory and table in `config.toml` compare with what is registered.
    pub home: HomePlugin,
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
pub struct RegisteredPluginUnit {
    /// The registered name, identity and code.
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
    /// The state of `config.toml` in the home against the registered configuration.
    pub home: HomeState,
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
        let against = self.against(&baseline.registered).await?;
        let judged = self.judge_space(&read, &against).await?;
        let JudgedSpace {
            configuration,
            plugins_unreadable,
            plugins,
            settings,
            profiles_unreadable,
            instructions,
        } = judged.with_failures(&self.follow_failures());
        let instructions = instruction_units(
            &baseline.view.instructions,
            &baseline.registered.instructions,
            instructions,
        );
        let node = node_units(&read.node, &baseline.node);
        let plugins = self
            .plugin_units(
                baseline.plugins,
                baseline.registered.plugins,
                plugins,
                &settings,
            )
            .await?;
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
                home: configuration,
            },
            instructions,
            recent_registrations: baseline.recent_registrations,
            earlier_registrations: baseline.earlier_registrations,
            plugins_unreadable,
            profiles_unreadable,
        };
        Ok((status, baseline.view))
    }

    /// Every plugin that runs, is registered or has a directory in the home, with its three
    /// layers.
    ///
    /// `home` holds the state of each source directory judged, and `settings` compares the
    /// table of any name.
    async fn plugin_units(
        &self,
        running: Vec<PluginStatus>,
        registered: BTreeMap<PluginName, RegisteredPlugin>,
        mut home: BTreeMap<PluginName, HomeState>,
        settings: &PluginTables,
    ) -> Result<BTreeMap<PluginName, PluginUnit>, DevelopmentError> {
        let running = running
            .into_iter()
            .map(|running| (running.name.clone(), running));
        let mut plugins = BTreeMap::new();
        for (name, (running, registered)) in by_name(running, registered) {
            let registered = match registered {
                Some(plugin) => {
                    let another_sdk = match plugin.directory() {
                        Some(directory) => self.built_with_another_sdk(directory).await?,
                        None => false,
                    };
                    Some(RegisteredPluginUnit {
                        another_sdk,
                        plugin,
                    })
                }
                None => None,
            };
            let home = HomePlugin {
                code: home.remove(&name),
                settings: settings.compare(&name),
            };
            let unit = PluginUnit {
                running,
                registered,
                home,
            };
            plugins.insert(name, unit);
        }
        // What is left are directories that neither run nor are registered.
        for (name, code) in home {
            let home = HomePlugin {
                code: Some(code),
                settings: settings.compare(&name),
            };
            let unit = PluginUnit {
                running: None,
                registered: None,
                home,
            };
            plugins.insert(name, unit);
        }
        Ok(plugins)
    }
}

/// Every file of standing instructions that is in effect on this node, registered or judged
/// in the home, with its three layers.
fn instruction_units(
    running: &BTreeMap<InstructionsFile, RegisteredUnit<Instructions>>,
    registered: &BTreeMap<InstructionsFile, RegisteredUnit<Instructions>>,
    mut home: BTreeMap<InstructionsFile, HomeState>,
) -> BTreeMap<InstructionsFile, InstructionsUnit> {
    let files: BTreeSet<_> = home
        .keys()
        .chain(running.keys())
        .chain(registered.keys())
        .cloned()
        .collect();
    let unit = |file: InstructionsFile| {
        let unit = InstructionsUnit {
            running: running.get(&file).map(|read| read.registration),
            registered: registered.get(&file).map(|held| held.registration),
            home: home.remove(&file),
        };
        (file, unit)
    };
    files.into_iter().map(unit).collect()
}

/// Each unit of the node's own intent that the home holds or the node registers, with its two
/// layers.
fn node_units(
    read: &HomeNode,
    baseline: &RegisteredNodeIntent,
) -> BTreeMap<NodeUnit, NodeUnitStatus> {
    let layers = |(unit, home)| {
        let registered = match unit {
            NodeUnit::Configuration => baseline
                .configuration
                .as_ref()
                .map(|held| &held.registration),
            NodeUnit::Instructions => baseline
                .instructions
                .as_ref()
                .map(|held| &held.registration),
        };
        let layers = NodeUnitStatus {
            registered: registered.cloned(),
            home,
        };
        (unit, layers)
    };
    read.judge(baseline).into_iter().map(layers).collect()
}
