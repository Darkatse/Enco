//! Standing instructions: the files that hold them in the Enco home, and their registered text.
use crate::{InvalidProfileName, ProfileName};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fmt, str::FromStr, sync::Arc};

/// The owner instructions file, relative to the Enco home.
pub const OWNER_INSTRUCTIONS_FILE: &str = "AGENTS.md";
/// The directory holding one instructions file per profile, relative to the Enco home.
pub const PROFILES_DIRECTORY: &str = "profiles";
/// What the name of a profile's instructions file adds to the profile's name.
pub(crate) const PROFILE_SUFFIX: &str = ".md";

/// One file of standing instructions in the Enco home.
///
/// Its text form is its path relative to the home, `AGENTS.md` or `profiles/<profile>.md`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum InstructionsFile {
    /// The owner instructions, read by Sessions that have the owner's context.
    Owner,
    /// The instructions of one profile, read by the Sessions that run it.
    Profile(ProfileName),
}

/// A path that names no file of standing instructions.
#[derive(Debug, thiserror::Error)]
#[error(
    "{0} is not an instructions file; use {OWNER_INSTRUCTIONS_FILE} or {PROFILES_DIRECTORY}/<profile>{PROFILE_SUFFIX}"
)]
pub struct InvalidInstructionsFile(String);

impl InstructionsFile {
    /// The instructions file that the entry `name` of the `profiles` directory is.
    ///
    /// None when the entry is no instructions file, which is one whose name does not end in
    /// `.md`; an instructions file is for the profile the rest of its name spells.
    pub fn in_profiles(name: &str) -> Option<Result<Self, InvalidProfileName>> {
        let profile = name.strip_suffix(PROFILE_SUFFIX)?;
        Some(profile.parse().map(Self::Profile))
    }
}

impl FromStr for InstructionsFile {
    type Err = InvalidInstructionsFile;

    fn from_str(path: &str) -> Result<Self, Self::Err> {
        if path == OWNER_INSTRUCTIONS_FILE {
            return Ok(Self::Owner);
        }
        path.strip_prefix(PROFILES_DIRECTORY)
            .and_then(|rest| rest.strip_prefix('/'))
            .and_then(Self::in_profiles)
            .and_then(Result::ok)
            .ok_or_else(|| InvalidInstructionsFile(path.into()))
    }
}

impl fmt::Display for InstructionsFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Owner => f.write_str(OWNER_INSTRUCTIONS_FILE),
            Self::Profile(profile) => {
                write!(f, "{PROFILES_DIRECTORY}/{profile}{PROFILE_SUFFIX}")
            }
        }
    }
}

impl Serialize for InstructionsFile {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for InstructionsFile {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?
            .parse()
            .map_err(serde::de::Error::custom)
    }
}

/// The text of one file of standing instructions, as a registration holds it.
///
/// A registration carries the text itself, so the text is bounded.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Instructions(Arc<str>);

impl Instructions {
    /// The longest text one file may hold, in bytes.
    pub const MAX_BYTES: usize = 64 * 1024;

    /// The text, as the file held it.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A text longer than a file of standing instructions may hold.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "instructions are {bytes} bytes long; a file holds at most {max}",
    max = Instructions::MAX_BYTES
)]
pub struct InstructionsTooLong {
    /// The length of the refused text, in bytes.
    pub bytes: usize,
}

impl TryFrom<String> for Instructions {
    type Error = InstructionsTooLong;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        if text.len() > Self::MAX_BYTES {
            return Err(InstructionsTooLong { bytes: text.len() });
        }
        Ok(Self(text.into()))
    }
}

impl Serialize for Instructions {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for Instructions {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?
            .try_into()
            .map_err(serde::de::Error::custom)
    }
}

/// What one registration changes in the standing instructions: each changed file's new text, or
/// none where the file is removed.
pub type InstructionsChanges = BTreeMap<InstructionsFile, Option<Instructions>>;

#[cfg(test)]
mod tests {
    use super::{Instructions, InstructionsFile};

    #[test]
    fn instructions_files_are_their_canonical_paths_at_the_json_boundary() {
        for path in [
            "agents.md",
            "./AGENTS.md",
            "profiles/",
            "profiles/.md",
            "profiles/default",
            "profiles/a/b.md",
            "profiles/a b.md",
            "profiles/...md",
        ] {
            assert!(serde_json::from_value::<InstructionsFile>(serde_json::json!(path)).is_err());
        }
        for path in ["AGENTS.md", "profiles/default.md", "profiles/notes.md.md"] {
            let parsed: InstructionsFile = serde_json::from_value(serde_json::json!(path)).unwrap();
            assert_eq!(
                serde_json::to_value(parsed).unwrap(),
                serde_json::json!(path)
            );
        }
        // An entry of `profiles` is an instructions file by its suffix alone.
        assert!(InstructionsFile::in_profiles("README").is_none());
        assert!(matches!(
            InstructionsFile::in_profiles("two words.md"),
            Some(Err(_))
        ));
    }

    #[test]
    fn instructions_are_bounded_at_the_json_boundary() {
        let longest = "字".repeat(Instructions::MAX_BYTES / "字".len());
        let read = |text: &str| serde_json::from_value::<Instructions>(serde_json::json!(text));
        assert!(matches!(read(&longest), Ok(text) if text.as_str() == longest));
        assert!(read(&format!("{longest}字")).is_err());
    }
}
