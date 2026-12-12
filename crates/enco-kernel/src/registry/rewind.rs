//! Which units a rewind from the latest registered state to an earlier one writes.
//!
//! It compares registered values only; reading and writing the home is the host's.
use super::*;
use std::collections::BTreeSet;

impl RegisteredIntent {
    /// Names are not rewound: each plugin keeps the directory of its latest name.
    pub fn rewind_scope(&self, target: &Self) -> RewindScope {
        let mut directories = BTreeMap::new();
        let mut addresses = BTreeMap::new();
        // The latest state is applied last, so its names win.
        for intent in [target, self] {
            for (name, plugin) in &intent.plugins {
                directories.insert(plugin.id, name.clone());
                addresses.insert(name.clone(), plugin.id);
            }
        }
        let changed = directories
            .keys()
            .copied()
            .filter(|id| self.source_of(*id) != target.source_of(*id))
            .collect();
        let instructions = self
            .instructions
            .keys()
            .chain(target.instructions.keys())
            .map(|file| (file.clone(), self.text_of(file) != target.text_of(file)))
            .collect();
        RewindScope {
            directories,
            addresses,
            changed,
            configuration: self.configuration().map(|config| config.source)
                != target.configuration().map(|config| config.source),
            instructions,
        }
    }
}

/// The paths a rewind between two accepted states can address, decided once for every caller.
pub struct RewindScope {
    /// The directory each identity is written to: its latest name, else its name at the target.
    directories: BTreeMap<PluginId, PluginName>,
    /// The identity a requested name addresses: the latest holder of the name, else the target's.
    addresses: BTreeMap<PluginName, PluginId>,
    changed: BTreeSet<PluginId>,
    configuration: bool,
    /// Each file of standing instructions either state registers, and whether its text differs
    /// between them.
    instructions: BTreeMap<InstructionsFile, bool>,
}

/// The configuration file, plugin directories and instruction files one rewind writes.
#[derive(Default)]
pub struct RewindSelection {
    /// Whether `config.toml` is written.
    pub configuration: bool,
    /// Each selected identity and the directory it is written to.
    pub plugins: BTreeMap<PluginId, PluginName>,
    /// The files of standing instructions it writes, or removes where the target has none.
    pub instructions: BTreeSet<InstructionsFile>,
}

impl RewindSelection {
    /// Every path it writes, as a rewind's arguments name them.
    pub fn paths(&self) -> Vec<IntentPath> {
        let configuration = self.configuration.then_some(IntentPath::Configuration);
        let plugins = self.plugins.values().cloned().map(IntentPath::Plugin);
        let instructions = self
            .instructions
            .iter()
            .cloned()
            .map(IntentPath::Instructions);
        configuration
            .into_iter()
            .chain(plugins)
            .chain(instructions)
            .collect()
    }
}

/// A requested rewind that the scope cannot address.
#[derive(Debug)]
pub enum ScopeError {
    /// Neither state registers anything at the path.
    Unknown(IntentPath),
    /// Two selected identities would be written to the same directory.
    Collision(PluginName),
    /// The path is a unit of the other scope than the registration rewound to.
    ///
    /// The Space's registrations hold no unit of a node's own intent, and a node's own hold no
    /// other.
    OtherScope(IntentPath),
}

impl RegisteredNodeIntent {
    /// The units a rewind from this state, the latest registered, to `target` writes: those
    /// `paths` name, or without paths every unit whose registered content differs.
    ///
    /// A path names a unit while either state registers it.
    pub fn rewind_units(
        &self,
        target: &Self,
        paths: Option<&[IntentPath]>,
    ) -> Result<BTreeSet<NodeUnit>, ScopeError> {
        fn configuration(intent: &RegisteredNodeIntent) -> Option<ContentHash> {
            Some(intent.configuration.as_ref()?.content.source)
        }
        fn instructions(intent: &RegisteredNodeIntent) -> Option<&Instructions> {
            Some(&intent.instructions.as_ref()?.content)
        }
        // Each unit with whether either state registers it, and whether the two differ.
        let units = [
            (
                NodeUnit::Configuration,
                configuration(self).or(configuration(target)).is_some(),
                configuration(self) != configuration(target),
            ),
            (
                NodeUnit::Instructions,
                instructions(self).or(instructions(target)).is_some(),
                instructions(self) != instructions(target),
            ),
        ];
        let Some(paths) = paths else {
            return Ok(units
                .into_iter()
                .filter_map(|(unit, _, differs)| differs.then_some(unit))
                .collect());
        };
        paths
            .iter()
            .map(|path| match path {
                IntentPath::Node(unit) => units
                    .iter()
                    .find_map(|(held, registered, _)| {
                        (held == unit && *registered).then_some(*unit)
                    })
                    .ok_or_else(|| ScopeError::Unknown(path.clone())),
                IntentPath::Configuration | IntentPath::Plugin(_) | IntentPath::Instructions(_) => {
                    Err(ScopeError::OtherScope(path.clone()))
                }
            })
            .collect()
    }
}

impl RewindScope {
    /// Every path whose registered value differs.
    pub fn changed(&self) -> Result<RewindSelection, ScopeError> {
        self.checked(RewindSelection {
            configuration: self.configuration,
            plugins: self
                .changed
                .iter()
                .map(|id| (*id, self.directories[id].clone()))
                .collect(),
            instructions: self
                .instructions
                .iter()
                .filter(|(_, differs)| **differs)
                .map(|(file, _)| file.clone())
                .collect(),
        })
    }

    /// Exactly the listed paths, each addressed by its name.
    pub fn select(&self, paths: &[IntentPath]) -> Result<RewindSelection, ScopeError> {
        let mut selection = RewindSelection::default();
        for path in paths {
            let unknown = || ScopeError::Unknown(path.clone());
            match path {
                IntentPath::Configuration => selection.configuration = true,
                IntentPath::Plugin(name) => {
                    let id = *self.addresses.get(name).ok_or_else(unknown)?;
                    selection.plugins.insert(id, self.directories[&id].clone());
                }
                IntentPath::Instructions(file) => {
                    if !self.holds(file) {
                        return Err(unknown());
                    }
                    selection.instructions.insert(file.clone());
                }
                IntentPath::Node(_) => return Err(ScopeError::OtherScope(path.clone())),
            }
        }
        self.checked(selection)
    }

    /// Whether either state registers `file`, so an explicit path addresses it.
    pub fn holds(&self, file: &InstructionsFile) -> bool {
        self.instructions.contains_key(file)
    }

    /// The directory of an identity when an explicit path addresses exactly that identity.
    pub fn addressable(&self, id: PluginId) -> Option<&PluginName> {
        self.directories
            .get(&id)
            .filter(|directory| self.addresses.get(*directory) == Some(&id))
    }

    /// Directories that several of these identities would be written to.
    pub fn collisions(&self, ids: impl IntoIterator<Item = PluginId>) -> BTreeSet<PluginName> {
        let mut seen = BTreeSet::new();
        ids.into_iter()
            .filter_map(|id| self.directories.get(&id))
            .filter(|directory| !seen.insert(*directory))
            .cloned()
            .collect()
    }

    fn checked(&self, selection: RewindSelection) -> Result<RewindSelection, ScopeError> {
        match self
            .collisions(selection.plugins.keys().copied())
            .into_iter()
            .next()
        {
            Some(directory) => Err(ScopeError::Collision(directory)),
            None => Ok(selection),
        }
    }
}
