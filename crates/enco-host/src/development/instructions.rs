//! The files of standing instructions in the home: which it holds, their text, and how each
//! stands against the registered text.
//!
//! Registration, status and history read the home through here, so they agree on the files it
//! holds and on which of them can be registered, whatever the file system's case rules.
use super::{
    Development, EntryError, EntryProblem, HomeComparison,
    error::{entry, io},
    read_entry,
};
use enco_core::{
    Instructions, InstructionsChanges, InstructionsFile, IntentPath, PROFILES_DIRECTORY,
    RegistrationId,
};
use enco_kernel::RegisteredInstructions;
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

/// The standing instructions a home holds, read once.
pub(super) struct HomeInstructions {
    /// Each file found, with its text or why the file cannot be registered.
    pub files: BTreeMap<InstructionsFile, Result<Instructions, EntryError>>,
    /// Why `profiles` cannot be listed; the profile files the home holds are then unknown, and
    /// `files` has none of them.
    pub unlisted: Option<EntryError>,
}

/// The two layers of one file of standing instructions: what is registered is what Rounds read.
#[derive(Serialize)]
pub struct InstructionsUnit {
    /// The registration that last changed the registered text; absent when none is registered.
    pub registered: Option<RegistrationId>,
    /// How the file in the home compares with the registered text; absent for a profile's file
    /// while `profiles` cannot be listed.
    pub home: Option<HomeComparison>,
}

/// How the home's copy of one file stands against its registered text.
enum Standing<'a> {
    /// The home holds the registered text.
    Registered,
    /// The home holds another text, or no file where a text is registered.
    Differs(Option<&'a Instructions>),
    /// The home's file cannot be registered as it is.
    Unusable(&'a EntryError),
    /// `profiles` cannot be listed, so whether the home holds the file is unknown.
    Unknown,
}

type Registered = BTreeMap<InstructionsFile, RegisteredInstructions>;

impl HomeInstructions {
    /// Each file the home holds or a registration registered, with its two layers.
    pub fn compare(&self, registered: &Registered) -> BTreeMap<InstructionsFile, InstructionsUnit> {
        self.standings(registered)
            .map(|(file, standing)| {
                let home = match standing {
                    Standing::Registered => Some(HomeComparison::Same),
                    Standing::Differs(Some(_)) => Some(HomeComparison::Changed),
                    Standing::Differs(None) => Some(HomeComparison::Removed),
                    Standing::Unusable(error) => Some(HomeComparison::Unreadable(error.clone())),
                    Standing::Unknown => None,
                };
                let registered = registered.get(file).map(|held| held.registration);
                (file.clone(), InstructionsUnit { registered, home })
            })
            .collect()
    }

    /// What registering the home changes in the registered instructions: the text of each file
    /// that differs, and the removal of each registered file the home lacks.
    ///
    /// Fails with every file that cannot be registered, and when `profiles` cannot be listed.
    pub fn changes(&self, registered: &Registered) -> Result<InstructionsChanges, Vec<EntryError>> {
        let mut errors: Vec<_> = self.unlisted.iter().cloned().collect();
        let mut changes = InstructionsChanges::new();
        for (file, standing) in self.standings(registered) {
            match standing {
                Standing::Differs(text) => {
                    changes.insert(file.clone(), text.cloned());
                }
                Standing::Unusable(error) => errors.push(error.clone()),
                Standing::Registered | Standing::Unknown => {}
            }
        }
        if errors.is_empty() {
            Ok(changes)
        } else {
            Err(errors)
        }
    }

    /// How each file the home holds or a registration registered stands, in file order.
    fn standings<'a>(
        &'a self,
        registered: &'a Registered,
    ) -> impl Iterator<Item = (&'a InstructionsFile, Standing<'a>)> {
        let files: BTreeSet<_> = self.files.keys().chain(registered.keys()).collect();
        files.into_iter().map(|file| {
            let held = registered.get(file).map(|held| &held.text);
            let standing = match self.files.get(file) {
                Some(Ok(text)) if Some(text) == held => Standing::Registered,
                Some(Ok(text)) => Standing::Differs(Some(text)),
                Some(Err(error)) => Standing::Unusable(error),
                None if self.unlisted.is_some() && matches!(file, InstructionsFile::Profile(_)) => {
                    Standing::Unknown
                }
                // Only a registered file is among those compared without being in the home.
                None => Standing::Differs(None),
            };
            (file, standing)
        })
    }
}

impl Development {
    /// Read every file of standing instructions in the home: `AGENTS.md` when it exists, and
    /// each `.md` entry of `profiles`.
    ///
    /// Other entries of `profiles` are no instructions and are left alone. A `.md` entry is the
    /// instructions of the profile its name spells, so one that spells none keeps the directory
    /// from being listed.
    pub(super) async fn instructions(&self) -> HomeInstructions {
        let mut files = BTreeMap::new();
        if let Some(owner) = self.read_instructions(&InstructionsFile::Owner).await {
            files.insert(InstructionsFile::Owner, owner);
        }
        let unlisted = match self.profile_files().await {
            Ok(profiles) => {
                for file in profiles {
                    if let Some(text) = self.read_instructions(&file).await {
                        files.insert(file, text);
                    }
                }
                None
            }
            Err(error) => Some(error),
        };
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

    /// The text of `file` in the home, or why it cannot be registered; none when the home has
    /// no such file.
    async fn read_instructions(
        &self,
        file: &InstructionsFile,
    ) -> Option<Result<Instructions, EntryError>> {
        let location = IntentPath::Instructions(file.clone()).locate(&self.home);
        read_entry(&location, tokio::fs::read)
            .await
            .transpose()
            .map(|bytes| bytes.and_then(|bytes| text(&location, bytes)))
    }
}

/// The instructions `bytes` hold, when they are text a registration can carry.
fn text(location: &Path, bytes: Vec<u8>) -> Result<Instructions, EntryError> {
    let text = String::from_utf8(bytes).map_err(|_| entry(location, EntryProblem::NotText))?;
    Instructions::try_from(text)
        .map_err(|error| entry(location, EntryProblem::TooLong { bytes: error.bytes }))
}
