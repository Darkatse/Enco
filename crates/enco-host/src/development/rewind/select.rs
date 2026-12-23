//! Which units a rewind writes, and what each is to hold.
//!
//! Without paths, those whose registered content differs between the registration rewound to and
//! the latest. A path names a unit while either registration, the home or its baseline holds
//! one there: a rewind then removes what neither registered, such as a draft of a unit that was
//! removed on another node.
use super::{Development, DevelopmentError};
use crate::development::{
    directories::{Directories, NameTaken},
    home::Against,
    scope::Files,
    stored::FileContent,
};
use enco_core::{ContentHash, IntentPath, PluginId, PluginName, RegistrationId};
use enco_kernel::RegisteredIntent;
use std::collections::{BTreeMap, BTreeSet};

/// The units a rewind writes, in the order of their paths.
pub(super) type Selected = BTreeMap<IntentPath, RewindUnit>;

/// What one unit is to hold, and the contents a draft differs from: the latest registered one
/// and the baseline.
pub(super) enum RewindUnit {
    /// A unit that is one file.
    File(FileTarget),
    /// A plugin directory of the Space.
    Plugin(PluginTarget),
}

/// A unit that is one file.
pub(super) struct FileTarget {
    /// What the registration rewound to holds; none removes the file.
    pub(super) target: Option<FileContent>,
    /// What the latest registration holds.
    pub(super) registered: Option<ContentHash>,
    /// This node's baseline of the file.
    pub(super) baseline: Option<ContentHash>,
}

/// A plugin directory of the Space.
pub(super) struct PluginTarget {
    pub(super) name: PluginName,
    /// The files the registration rewound to holds; none removes the directory.
    pub(super) target: Option<ContentHash>,
    /// The files the latest registration holds.
    pub(super) registered: Option<ContentHash>,
    /// This node's baseline of the directory: a file that is still the baseline's is no edit.
    pub(super) baseline: Option<ContentHash>,
    /// The latest registration accepted.
    pub(super) latest: RegistrationId,
}

impl Development {
    /// The files a rewind writes, in either scope: those `paths` name, or without paths every
    /// one that `target` and `latest` hold differently.
    pub(super) async fn select_files(
        &self,
        paths: Option<&[IntentPath]>,
        mut target: Files,
        latest: &Files,
        baseline: impl Fn(&IntentPath) -> Option<ContentHash>,
    ) -> Result<Selected, DevelopmentError> {
        let hash = |files: &Files, path: &IntentPath| files.get(path).map(FileContent::hash);
        let named: BTreeSet<_> = match paths {
            Some(paths) => paths
                .iter()
                .filter(|path| !matches!(path, IntentPath::Plugin(_)))
                .cloned()
                .collect(),
            None => target
                .keys()
                .chain(latest.keys())
                .filter(|path| hash(&target, path) != hash(latest, path))
                .cloned()
                .collect(),
        };
        let mut files = Selected::new();
        for path in named {
            let file = FileTarget {
                target: target.remove(&path),
                registered: hash(latest, &path),
                baseline: baseline(&path),
            };
            let held = file.target.is_some() || file.registered.or(file.baseline).is_some();
            if !held && self.read_home_file(&path).await?.is_none() {
                return Err(DevelopmentError::RewindPath { path });
            }
            files.insert(path, RewindUnit::File(file));
        }
        Ok(files)
    }

    /// The plugin directories a rewind to `target` writes: those `paths` name, or without paths
    /// every one whose registered files differ from the latest registration's.
    pub(super) async fn select_plugins(
        &self,
        paths: Option<&[IntentPath]>,
        target: &RegisteredIntent,
        against: &Against<'_>,
    ) -> Result<Selected, DevelopmentError> {
        let latest = against.intent();
        let directories = Directories::named_by(latest, target);
        let selected = match paths {
            Some(paths) => self.named_directories(paths, &directories, against).await?,
            None => directories
                .plugins()
                .filter(|(plugin, _)| target.tree_of(*plugin) != latest.tree_of(*plugin))
                .map(|(plugin, directory)| match directory {
                    Ok(name) => Ok((name.clone(), Some(plugin))),
                    Err(NameTaken(name)) => Err(DevelopmentError::RewindNameTaken {
                        path: IntentPath::Plugin(name.clone()),
                    }),
                })
                .collect::<Result<_, _>>()?,
        };
        let latest_id = latest.accepted()?.id;
        let mut plugins = Selected::new();
        for (name, plugin) in selected {
            let path = IntentPath::Plugin(name.clone());
            let unit = PluginTarget {
                name,
                target: plugin.and_then(|plugin| target.tree_of(plugin)),
                registered: plugin.and_then(|plugin| latest.tree_of(plugin)),
                baseline: against.baseline(&path),
                latest: latest_id,
            };
            plugins.insert(path, RewindUnit::Plugin(unit));
        }
        Ok(plugins)
    }

    /// The directory to write for each plugin path among `paths`, with its plugin; no plugin
    /// where neither registration has one at the path.
    async fn named_directories(
        &self,
        paths: &[IntentPath],
        directories: &Directories,
        against: &Against<'_>,
    ) -> Result<Vec<(PluginName, Option<PluginId>)>, DevelopmentError> {
        let mut named = Vec::new();
        for path in paths {
            let IntentPath::Plugin(name) = path else {
                continue;
            };
            if let Some((plugin, directory)) = directories.addressed(name) {
                named.push((directory.clone(), Some(plugin)));
            } else if against.baseline(path).is_some()
                || self.read_plugin_directory(name).await?.exists()
            {
                named.push((name.clone(), None));
            } else {
                return Err(DevelopmentError::RewindPath { path: path.clone() });
            }
        }
        Ok(named)
    }
}
