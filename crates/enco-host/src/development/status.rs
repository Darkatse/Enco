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
    Behind, DeclinedAlignment, PluginStatus, RegisteredPlugin, RegistrationDetails, Registry,
    SettingsError, UnservedUse, View,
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
    /// This host's factory code for the plugin, absent when it ships none.
    pub fn factory(&self) -> Option<ContentHash> {
        let registered = self.registered.as_ref()?;
        registered
            .plugin
            .factory
            .as_ref()
            .map(|factory| factory.artifact)
    }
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
    /// Registration of the configuration in use; it differs from the registered one after a
    /// rollback.
    pub running: RegistrationId,
    /// Registration of the configuration the latest registrations selected.
    pub registered: RegistrationId,
    /// How `config.toml` in the home compares with the registered configuration.
    pub home: HomeComparison,
    /// Tables in the running configuration that this host cannot interpret.
    pub invalid: Vec<SettingsError>,
    /// Configured uses that no running plugin can serve now.
    pub unavailable_uses: Vec<UnservedUse>,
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
        for running in baseline.plugins {
            let name = running.name.clone();
            plugins.entry(name).or_default().running = Some(running);
        }
        for (name, plugin) in baseline.registered.plugins {
            let another_sdk = match &plugin.code {
                Some(code) => self.built_with_another_sdk(code).await?,
                None => false,
            };
            plugins.entry(name).or_default().registered = Some(RegisteredUnit {
                another_sdk,
                plugin,
            });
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
                running: baseline.config.running,
                registered: baseline.config.registered,
                home: home.configuration,
                invalid: baseline.config.invalid,
                unavailable_uses: baseline.config.unavailable_uses,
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
