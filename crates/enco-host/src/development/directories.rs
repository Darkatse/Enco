//! Which directory under `plugins` is each plugin's, by the names of one of two registrations.
//!
//! A plugin is the same one through every rename, so a comparison and a rewind find it by its
//! identity and take one registration's names: a rewind those of the latest, since names are not
//! rewound. A plugin that registration lacks keeps the name it has in the other, unless another
//! plugin has that name now: the directory is then that plugin's.
use enco_core::{PluginId, PluginName};
use enco_kernel::RegisteredIntent;
use std::collections::BTreeMap;

/// The directories of the plugins that either of two registrations has, by the names of one.
#[derive(Default)]
pub(super) struct Directories {
    /// The name of each plugin: the one it has in the naming registration, else in the other.
    names: BTreeMap<PluginId, PluginName>,
    /// The plugin of each name: the one that has it in the naming registration, else in the other.
    holders: BTreeMap<PluginName, PluginId>,
}

/// The name of a plugin that has no directory, because another plugin has the name.
pub(super) struct NameTaken<'a>(pub &'a PluginName);

impl Directories {
    /// The directories by the names of `naming`, and those of the plugins only `other` has.
    pub fn named_by(naming: &RegisteredIntent, other: &RegisteredIntent) -> Self {
        let mut names = BTreeMap::new();
        let mut holders = BTreeMap::new();
        // The naming one is read last, so its names win.
        for intent in [other, naming] {
            for (name, plugin) in &intent.plugins {
                names.insert(plugin.id, name.clone());
                holders.insert(name.clone(), plugin.id);
            }
        }
        Self { names, holders }
    }

    /// Each plugin with its directory; fails where its name was taken.
    ///
    /// So a directory is only ever that of the plugin its name addresses.
    pub fn plugins(&self) -> impl Iterator<Item = (PluginId, Result<&PluginName, NameTaken<'_>>)> {
        self.names.iter().map(|(plugin, name)| {
            let directory = if self.holders.get(name) == Some(plugin) {
                Ok(name)
            } else {
                Err(NameTaken(name))
            };
            (*plugin, directory)
        })
    }

    /// The plugin that `plugins/<name>` addresses, with its directory; none when neither
    /// registration has a plugin of the name.
    ///
    /// The directory has another name where the plugin was renamed. It is never a taken one: a
    /// taken name addresses the plugin that took it.
    pub fn addressed(&self, name: &PluginName) -> Option<(PluginId, &PluginName)> {
        let plugin = *self.holders.get(name)?;
        Some((plugin, self.names.get(&plugin)?))
    }
}
