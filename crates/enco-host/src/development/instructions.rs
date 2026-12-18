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

/// The three layers of one file of standing instructions.
///
/// The text in effect is the one the registration this node has followed through left. So it
/// is the registered one, unless the node stays behind the latest registration.
#[derive(Serialize)]
pub struct InstructionsUnit {
    /// The registration that last changed the text in effect on this node, which its Rounds
    /// read where they read the file; absent when none is in effect.
    pub running: Option<RegistrationId>,
    /// The registration that last changed the registered text; absent when none is registered.
    pub registered: Option<RegistrationId>,
    /// How the file in the home compares with the registered text; absent for a profile's file
    /// while `profiles` cannot be listed.
    pub home: Option<HomeComparison>,
}

/// How a file of text the home holds, or lacks, stands against its registered text.
///
/// It is the one judgement of whether registering the home changes the file: status shows it,
/// and an apply registers by it.
pub(super) enum Standing<'a> {
    /// The home holds the registered text.
    Registered,
    /// The home holds another text, or no file where a text is registered.
    Differs(Option<&'a Instructions>),
}

impl<'a> Standing<'a> {
    /// How a file stands that the home holds as `home` and that is registered as `registered`;
    /// none when it is in neither.
    pub(super) fn of(
        home: Option<&'a Instructions>,
        registered: Option<&Instructions>,
    ) -> Option<Self> {
        match (home, registered) {
            (None, None) => None,
            (home, registered) if home == registered => Some(Self::Registered),
            (home, _) => Some(Self::Differs(home)),
        }
    }

    /// The standing as the home layer of the file shows it.
    pub(super) fn comparison(&self) -> HomeComparison {
        match self {
            Self::Registered => HomeComparison::Same,
            Self::Differs(Some(_)) => HomeComparison::Changed,
            Self::Differs(None) => HomeComparison::Removed,
        }
    }
}

type Registered = BTreeMap<InstructionsFile, RegisteredInstructions>;

impl HomeInstructions {
    /// Each file that is in the home, in effect on this node or registered, with its three
    /// layers.
    ///
    /// `running` are the files in effect on this node, `registered` those the latest
    /// registration leaves registered; the home is compared with the latter.
    pub fn compare(
        &self,
        running: &Registered,
        registered: &Registered,
    ) -> BTreeMap<InstructionsFile, InstructionsUnit> {
        let files = self.files.keys().chain(running.keys());
        let files: BTreeSet<_> = files.chain(registered.keys()).collect();
        let unit = |file: &InstructionsFile| {
            let held = registered.get(file);
            let home = match self.files.get(file) {
                Some(Err(error)) => Some(HomeComparison::Unreadable(error.clone())),
                None if self.unlisted.is_some() && matches!(file, InstructionsFile::Profile(_)) => {
                    None
                }
                usable => {
                    let text = usable.and_then(|text| text.as_ref().ok());
                    let standing = Standing::of(text, held.map(|held| &held.text));
                    // In neither: the text is still in effect here, and the latest registration
                    // removed it.
                    Some(standing.map_or(HomeComparison::Absent, |standing| standing.comparison()))
                }
            };
            let unit = InstructionsUnit {
                running: running.get(file).map(|read| read.registration),
                registered: held.map(|held| held.registration),
                home,
            };
            (file.clone(), unit)
        };
        files.into_iter().map(unit).collect()
    }

    /// The text of every file, when each can be registered as it is and `profiles` can be
    /// listed; else every entry that stands in the way.
    pub fn texts(self) -> Result<BTreeMap<InstructionsFile, Instructions>, Vec<EntryError>> {
        let mut unusable: Vec<_> = self.unlisted.into_iter().collect();
        let mut texts = BTreeMap::new();
        for (file, text) in self.files {
            match text {
                Ok(text) => drop(texts.insert(file, text)),
                Err(error) => unusable.push(error),
            }
        }
        if unusable.is_empty() {
            Ok(texts)
        } else {
            Err(unusable)
        }
    }
}

/// What registering the texts the home holds changes in the registered instructions.
///
/// That is the text of each file that differs, and the removal of each registered file the
/// home lacks.
pub(super) fn changes(
    home: &BTreeMap<InstructionsFile, Instructions>,
    registered: &Registered,
) -> InstructionsChanges {
    let files: BTreeSet<_> = home.keys().chain(registered.keys()).collect();
    let change = |file: &InstructionsFile| {
        let held = registered.get(file).map(|held| &held.text);
        match Standing::of(home.get(file), held)? {
            Standing::Differs(text) => Some((file.clone(), text.cloned())),
            Standing::Registered => None,
        }
    };
    files.into_iter().filter_map(change).collect()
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
        read(&IntentPath::Instructions(file.clone()).locate(&self.home)).await
    }
}

/// The text of the file at `location`, or why it cannot be registered; none when there is no
/// such file.
pub(super) async fn read(location: &Path) -> Option<Result<Instructions, EntryError>> {
    read_entry(location, tokio::fs::read)
        .await
        .transpose()
        .map(|bytes| bytes.and_then(|bytes| text(location, bytes)))
}

/// The instructions `bytes` hold, when they are text a registration can carry.
fn text(location: &Path, bytes: Vec<u8>) -> Result<Instructions, EntryError> {
    let text = String::from_utf8(bytes).map_err(|_| entry(location, EntryProblem::NotText))?;
    Instructions::try_from(text)
        .map_err(|error| entry(location, EntryProblem::TooLong { bytes: error.bytes }))
}
