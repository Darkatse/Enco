//! Reads every unit of intent from the home through one set of filesystem rules.
//!
//! Each single-file unit carries its exact bytes beside whether registration can use them as
//! they are, so history diffs unusable text while status and registration report why it cannot
//! be used. Rewind reads only the units it writes, through the same primitives.
use crate::development::{
    Development, DevelopmentError, EntryError, EntryProblem,
    error::{entry, io},
    instructions::HomeInstructions,
    intent::ConfigurationInput,
    node::{HomeNode, NodeUnits},
    scope::FileUnit,
    tree::{Directory, FileTree, Ownership},
};
use enco_core::{
    ContentHash, Instructions, InstructionsFile, IntentPath, NodeUnit, PLUGINS_DIRECTORY,
    PROFILES_DIRECTORY, PluginName, Scope,
};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

/// One single-file unit read from the home: its exact bytes, and what registration takes from
/// them or why the file cannot be used as it is.
pub(in crate::development) struct HomeFile<T> {
    pub bytes: Vec<u8>,
    pub parsed: Result<T, EntryError>,
}

/// A single-file unit as the home holds it: none when no entry is there; else the file read, or
/// why the entry cannot be read.
pub(in crate::development) type HomeEntry<T> = Option<Result<HomeFile<T>, EntryError>>;

impl<T> HomeFile<T> {
    /// Content address of the exact bytes read from the home.
    pub fn hash(&self) -> ContentHash {
        ContentHash::of(&self.bytes)
    }

    /// The exact bytes of the file `read` found, or why its entry cannot be read.
    ///
    /// Whether they can be registered is left aside, so history still compares text that cannot.
    pub fn raw(read: &Result<Self, EntryError>) -> Result<&[u8], &EntryError> {
        read.as_ref().map(|file| file.bytes.as_slice())
    }

    /// What registration takes from the unit `entry` holds, beside the file it was read from;
    /// none when the home has no entry there.
    ///
    /// Fails with why the unit cannot be used as it is: its entry cannot be read, or what was
    /// read cannot be registered.
    pub fn usable(
        entry: Option<&Result<Self, EntryError>>,
    ) -> Result<Option<(&Self, &T)>, &EntryError> {
        let Some(read) = entry else {
            return Ok(None);
        };
        let file = read.as_ref()?;
        Ok(Some((file, file.parsed.as_ref()?)))
    }
}

impl HomeFile<Value> {
    /// Turn a parsed configuration file into the input registration takes.
    pub fn into_configuration(self) -> Result<ConfigurationInput, EntryError> {
        let document = self.parsed?;
        Ok(ConfigurationInput {
            bytes: self.bytes,
            document,
        })
    }
}

/// What the home holds of every unit of intent, read once: each entry's bytes and whether it
/// can be used as it is.
pub(in crate::development) struct Home {
    /// `config.toml`.
    pub configuration: HomeEntry<Value>,
    /// Each plugin directory with its files, or why `plugins` cannot be listed.
    pub plugins: Result<BTreeMap<PluginName, Result<FileTree, EntryError>>, EntryError>,
    /// The files of standing instructions.
    pub instructions: HomeInstructions,
    /// The units of the node's own intent.
    pub node: HomeNode,
}

/// A home every unit of which can be used as it is: what an apply registers from.
pub(in crate::development) struct Units {
    /// The units of the Space's intent.
    pub space: SpaceUnits,
    /// The units of the node's own intent.
    pub node: NodeUnits,
}

/// The Space's units in the home, each of which can be used as it is.
pub(in crate::development) struct SpaceUnits {
    pub configuration: ConfigurationInput,
    pub plugins: BTreeMap<PluginName, FileTree>,
    pub instructions: BTreeMap<InstructionsFile, Instructions>,
}

impl Home {
    /// Every single-file unit of `scope` the home has an entry for, with its exact bytes or why
    /// the entry cannot be read.
    pub fn files(&self, scope: Scope) -> Vec<(FileUnit, Result<&[u8], &EntryError>)> {
        match scope {
            Scope::Space => {
                let configuration = self.configuration.iter().map(HomeFile::raw);
                let instructions = self.instructions.files.iter();
                configuration
                    .map(|raw| (FileUnit::Configuration, raw))
                    .chain(instructions.map(|(file, read)| {
                        (FileUnit::Instructions(file.clone()), HomeFile::raw(read))
                    }))
                    .collect()
            }
            Scope::Node => {
                let configuration = self.node.configuration.iter().map(HomeFile::raw);
                let instructions = self.node.instructions.iter().map(HomeFile::raw);
                configuration
                    .map(|raw| (FileUnit::Node(NodeUnit::Configuration), raw))
                    .chain(instructions.map(|raw| (FileUnit::Node(NodeUnit::Instructions), raw)))
                    .collect()
            }
        }
    }

    /// `config.toml` as registration takes it, beside the file it was read from.
    ///
    /// Fails with why it cannot be used as it is. A home without the file is such a case, since
    /// no registration removes it; `root` is the home, which names the file then.
    pub fn usable_configuration(
        &self,
        root: &Path,
    ) -> Result<(&HomeFile<Value>, &Value), EntryError> {
        HomeFile::usable(self.configuration.as_ref())
            .map_err(EntryError::clone)?
            .ok_or_else(|| missing_configuration(root))
    }

    /// Every unit, when each entry can be used as it is; else every entry that cannot.
    ///
    /// A home without `config.toml` cannot be registered either, as
    /// [`Home::usable_configuration`] says; `root` is the home.
    pub fn units(self, root: &Path) -> Result<Units, Vec<EntryError>> {
        let mut unusable = Vec::new();
        let configuration = self
            .configuration
            .unwrap_or_else(|| Err(missing_configuration(root)))
            .and_then(HomeFile::into_configuration);
        let configuration = usable(configuration, &mut unusable);
        let plugins = usable(self.plugins, &mut unusable).map(|directories| {
            let usable = |(name, tree)| Some((name, usable(tree, &mut unusable)?));
            directories.into_iter().filter_map(usable).collect()
        });
        let instructions = self.instructions.texts();
        let node = self.node.units();
        match (configuration, plugins, instructions, node) {
            (Some(configuration), Some(plugins), Ok(instructions), Ok(node))
                if unusable.is_empty() =>
            {
                Ok(Units {
                    space: SpaceUnits {
                        configuration,
                        plugins,
                        instructions,
                    },
                    node,
                })
            }
            (_, _, instructions, node) => {
                unusable.extend(instructions.err().into_iter().flatten());
                unusable.extend(node.err().into_iter().flatten());
                Err(unusable)
            }
        }
    }
}

/// Why the home at `root` cannot be registered while it holds no `config.toml`.
fn missing_configuration(root: &Path) -> EntryError {
    entry(
        IntentPath::Configuration.locate(root),
        EntryProblem::Missing,
    )
}

/// The entry, when it can be used as it is; else why it cannot joins `unusable`.
fn usable<T>(entry: Result<T, EntryError>, unusable: &mut Vec<EntryError>) -> Option<T> {
    entry.map_err(|error| unusable.push(error)).ok()
}

impl Development {
    /// Read every unit of intent in the home. An entry that cannot be used as it is is a fact
    /// of what is read; any other failure stops the reading.
    pub(in crate::development) async fn read_home(&self) -> Result<Home, DevelopmentError> {
        let plugins = match self.read_directories().await {
            Ok(names) => {
                let mut directories = BTreeMap::new();
                for name in names {
                    let tree = match self.read_plugin_directory(&name).await {
                        Ok(directory) => Ok(directory.value),
                        Err(DevelopmentError::Entry(error)) => Err(error),
                        Err(error) => return Err(error),
                    };
                    directories.insert(name, tree);
                }
                Ok(directories)
            }
            Err(error) => Err(error),
        };
        Ok(Home {
            configuration: read_unit_file(
                &IntentPath::Configuration.locate(&self.home),
                parse_toml,
            )
            .await,
            plugins,
            instructions: self.read_instructions_home().await,
            node: self.read_node_home().await,
        })
    }

    /// Read every unit of intent in the home as an apply registers from it.
    ///
    /// Fails with every entry that cannot be used as it is, before anything is compared, built
    /// or registered.
    pub(in crate::development) async fn units(&self) -> Result<Units, DevelopmentError> {
        self.read_home()
            .await?
            .units(&self.home)
            .map_err(|unusable| {
                DevelopmentError::Preparation(unusable.into_iter().map(Into::into).collect())
            })
    }

    /// Read the raw bytes of one single-file unit in the home; none when no entry is there.
    pub(in crate::development) async fn read_home_file(
        &self,
        path: &IntentPath,
    ) -> Result<Option<Vec<u8>>, EntryError> {
        read_entry(&path.locate(&self.home), tokio::fs::read).await
    }

    /// Read one plugin source directory in the home, honoring only its own ignore rules.
    pub(in crate::development) async fn read_plugin_directory(
        &self,
        name: &PluginName,
    ) -> Result<Directory, DevelopmentError> {
        let location = IntentPath::Plugin(name.clone()).locate(&self.home);
        Directory::read(&location, Ownership::Source).await
    }

    /// Every directory or link under `plugins`; each must carry a plugin name.
    async fn read_directories(&self) -> Result<BTreeSet<PluginName>, EntryError> {
        let path = self.home.join(PLUGINS_DIRECTORY);
        let Some(mut entries) = read_entry(&path, tokio::fs::read_dir).await? else {
            return Ok(BTreeSet::new());
        };
        let mut names = BTreeSet::new();
        while let Some(item) = entries
            .next_entry()
            .await
            .map_err(|error| io(&path, &error))?
        {
            let location = item.path();
            let kind = item
                .file_type()
                .await
                .map_err(|error| io(&location, &error))?;
            if !kind.is_dir() && !kind.is_symlink() {
                continue;
            }
            let name = item
                .file_name()
                .into_string()
                .map_err(|_| entry(&location, EntryProblem::NotUtf8))?;
            names.insert(
                name.parse()
                    .map_err(|_| entry(&location, EntryProblem::NotPluginName))?,
            );
        }
        Ok(names)
    }

    /// Read `AGENTS.md` and each `.md` entry of `profiles`.
    ///
    /// Other entries of `profiles` are left alone. A `.md` entry whose name spells no profile
    /// keeps the directory from being listed.
    async fn read_instructions_home(&self) -> HomeInstructions {
        let (listed, unlisted) = match self.profile_files().await {
            Ok(profiles) => (profiles, None),
            Err(error) => (Vec::new(), Some(error)),
        };
        let mut files = BTreeMap::new();
        for file in std::iter::once(InstructionsFile::Owner).chain(listed) {
            let location = IntentPath::Instructions(file.clone()).locate(&self.home);
            if let Some(read) = read_unit_file(&location, parse_instructions).await {
                files.insert(file, read);
            }
        }
        HomeInstructions { files, unlisted }
    }

    /// The instructions files in `profiles`; none when the directory is missing.
    async fn profile_files(&self) -> Result<Vec<InstructionsFile>, EntryError> {
        let directory = self.home.join(PROFILES_DIRECTORY);
        let Some(mut entries) = read_entry(&directory, tokio::fs::read_dir).await? else {
            return Ok(Vec::new());
        };
        let mut files = Vec::new();
        while let Some(item) = entries
            .next_entry()
            .await
            .map_err(|error| io(&directory, &error))?
        {
            let name = item.file_name();
            // Whether an entry is an instructions file shows in its name's end, which survives
            // a name that is not UTF-8.
            match (
                InstructionsFile::in_profiles(&name.to_string_lossy()),
                name.to_str(),
            ) {
                (None, _) => {}
                (Some(Ok(file)), Some(_)) => files.push(file),
                (Some(Err(_)), Some(_)) => {
                    return Err(entry(item.path(), EntryProblem::NotProfileName));
                }
                (Some(_), None) => return Err(entry(item.path(), EntryProblem::NotUtf8)),
            }
        }
        Ok(files)
    }

    /// Read the node's own intent from the home.
    async fn read_node_home(&self) -> HomeNode {
        let configuration = IntentPath::Node(NodeUnit::Configuration).locate(&self.home);
        let instructions = IntentPath::Node(NodeUnit::Instructions).locate(&self.home);
        HomeNode {
            configuration: read_unit_file(&configuration, parse_toml).await,
            instructions: read_unit_file(&instructions, parse_instructions).await,
        }
    }
}

/// Read the single-file unit at `location`, keeping its bytes beside whether they parse.
///
/// An entry larger than one piece of registered content may be is not read as a unit, and its
/// bytes are not kept. Registered content crosses to another node whole, which sets the limit;
/// it holds here for every single-file unit alike.
async fn read_unit_file<T>(
    location: &Path,
    parse: impl FnOnce(&Path, &[u8]) -> Result<T, EntryError>,
) -> HomeEntry<T> {
    let read = read_entry(location, tokio::fs::read).await.transpose()?;
    Some(read.and_then(|bytes| {
        if bytes.len() > crate::CONTENT_MAX_BYTES {
            let bytes = bytes.len();
            return Err(entry(location, EntryProblem::TooLarge { bytes }));
        }
        let parsed = parse(location, &bytes);
        Ok(HomeFile { bytes, parsed })
    }))
}

/// Parse TOML configuration bytes into the JSON document registration checks.
fn parse_toml(path: &Path, bytes: &[u8]) -> Result<Value, EntryError> {
    let text = std::str::from_utf8(bytes).map_err(|_| entry(path, EntryProblem::NotText))?;
    let document: toml::Value = toml::from_str(text)
        .map_err(|error: toml::de::Error| entry(path, EntryProblem::Toml(error.to_string())))?;
    serde_json::to_value(document)
        .map_err(|error| entry(path, EntryProblem::Toml(error.to_string())))
}

/// Parse standing instructions bytes into the text a registration carries.
fn parse_instructions(path: &Path, bytes: &[u8]) -> Result<Instructions, EntryError> {
    let text = std::str::from_utf8(bytes).map_err(|_| entry(path, EntryProblem::NotText))?;
    Instructions::try_from(text.to_owned())
        .map_err(|error| entry(path, EntryProblem::TooLong { bytes: error.bytes }))
}

/// Read the home's entry at `path` with `read`, which follows links; none when the home has no
/// entry there.
///
/// A link whose target is gone reads as not found while the entry is there, so it fails like
/// any other entry that cannot be read; only an entry that is itself missing is absent.
pub(in crate::development) async fn read_entry<T>(
    path: &Path,
    read: impl AsyncFnOnce(PathBuf) -> std::io::Result<T>,
) -> Result<Option<T>, EntryError> {
    let missing = |error: &std::io::Error| error.kind() == std::io::ErrorKind::NotFound;
    match read(path.to_owned()).await {
        Ok(value) => Ok(Some(value)),
        Err(error)
            if missing(&error)
                && tokio::fs::symlink_metadata(path)
                    .await
                    .is_err_and(|error| missing(&error)) =>
        {
            Ok(None)
        }
        Err(error) => Err(io(path, &error)),
    }
}
