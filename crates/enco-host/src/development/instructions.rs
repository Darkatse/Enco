//! Standing instructions in the home: what was read, their status row, and what registering
//! them changes.
//!
//! Filesystem reading lives in `home::read` and judgement in `home`, so status, history and
//! registration agree on every file.
use super::{
    EntryError, HomeState,
    home::{HomeFile, judge_instructions},
};
use enco_core::{Instructions, InstructionsChanges, InstructionsFile, RegistrationId};
use enco_kernel::RegisteredInstructions;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

/// The standing instructions a home holds, read once.
pub(super) struct HomeInstructions {
    /// Each file found, with its bytes and parsed text, or why the entry could not be read.
    pub files: BTreeMap<InstructionsFile, Result<HomeFile<Instructions>, EntryError>>,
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
    /// The state of the file in the home against the registered text.
    ///
    /// Absent when neither the home nor the latest registration holds the file, or for a
    /// profile's file while `profiles` cannot be listed.
    pub home: Option<HomeState>,
}

type Registered = BTreeMap<InstructionsFile, RegisteredInstructions>;

impl HomeInstructions {
    /// The text of every file, when each can be registered as it is and `profiles` can be
    /// listed; else every entry that stands in the way.
    pub fn texts(self) -> Result<BTreeMap<InstructionsFile, Instructions>, Vec<EntryError>> {
        let mut unusable: Vec<_> = self.unlisted.into_iter().collect();
        let mut texts = BTreeMap::new();
        for (file, read) in self.files {
            match read.and_then(|file| file.parsed) {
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
        let text = home.get(file);
        let held = registered.get(file).map(|held| &held.text);
        judge_instructions(text, held)?
            .is_registrable()
            .then(|| (file.clone(), text.cloned()))
    };
    files.into_iter().filter_map(change).collect()
}
