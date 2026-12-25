//! A development operation that failed, and the errors any of them may meet.
//!
//! What only one operation fails for stands beside that operation, as facts that `status` puts
//! into words. What several meet is passed up as an error, whose message is its one text.
//! `status` decides what repairs either.
use super::{
    ApplyFailure, HistoryFailure, RenameFailure, RewindArguments, RewindFailure, ScaffoldFailure,
};
use crate::{markdown::location, store::InvalidSourcePath};
use enco_core::{PluginName, ProfileName, RegisteredText, code};
use enco_kernel::{NodeRegistered, RegistryError, StoreError};
use serde::Serialize;
use std::path::PathBuf;

/// A failed development operation: what it had done by then, and why it failed.
///
/// Its message, which `status` writes, says both, and what to do next.
#[derive(Debug)]
pub enum Failed {
    /// Registering the home as it is now, after building the plugins whose source changed.
    Apply {
        /// The registration of the node's own intent it had made, which stands.
        node: Option<NodeRegistered>,
        /// Why it failed.
        cause: ApplyFailure,
    },
    /// Registering the home as the Space's first registration, as the node that founds the Space
    /// starts.
    FirstStart(ApplyFailure),
    /// Starting on what is registered, whatever the home holds.
    Start(CommonError),
    /// Registering another name for a plugin, wherever it is named.
    Rename {
        /// The plugin's current name.
        name: PluginName,
        /// The name it was to take.
        to: PluginName,
        /// Why it failed.
        cause: RenameFailure,
    },
    /// Writing parts of the home back to what an earlier registration registered.
    Rewind {
        /// What was asked for.
        arguments: RewindArguments,
        /// The files and directories it had written or removed.
        written: Vec<PathBuf>,
        /// Why it failed.
        cause: RewindFailure,
    },
    /// Creating a plugin directory from the template or a factory plugin's source.
    Scaffold {
        /// The files and directories it had written.
        written: Vec<PathBuf>,
        /// Why it failed.
        cause: ScaffoldFailure,
    },
    /// Reading the registration history or comparing two points in it.
    History(HistoryFailure),
    /// Reading how the home, the registrations and what runs compare.
    Status(CommonError),
}

/// Why any development operation may fail, whatever it was asked for.
#[derive(Debug, thiserror::Error)]
pub enum CommonError {
    /// A file or directory in the home cannot be used as it is.
    #[error(transparent)]
    Entry(#[from] EntryError),
    /// The registry rejected the change or could not complete it.
    #[error(transparent)]
    Registry(RegistryError),
    /// Enco itself is at fault, which no change of the home repairs.
    #[error(transparent)]
    Host(#[from] HostFault),
    /// The caller cancelled the operation before it finished.
    #[error("cancelled")]
    Cancelled,
    /// Enco stopped in the middle of the operation, and no record says how it came out.
    #[error("Enco stopped in the middle of this call")]
    Interrupted,
}

/// A fault of Enco itself: of its store, of what the store holds, or of its own machinery.
#[derive(Debug, thiserror::Error)]
pub enum HostFault {
    /// Enco's store could not read or write.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// Content in Enco's store cannot be read back, such as a malformed file manifest.
    #[error("stored content is corrupt: {0}")]
    Corrupt(String),
    /// Something else, such as starting a process or reading the files Enco embeds.
    #[error("the host failed: {0}")]
    Other(String),
}

/// A file or directory in the home that cannot be used as it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, thiserror::Error)]
#[error("{} {problem}", location(path))]
pub struct EntryError {
    /// The file or directory.
    pub path: PathBuf,
    /// What is wrong with it.
    pub problem: EntryProblem,
}

/// What is wrong with a file or directory in the home.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, thiserror::Error)]
#[serde(tag = "problem", content = "detail", rename_all = "snake_case")]
pub enum EntryProblem {
    /// The operating system refused to read or write it; the text is its message.
    #[error("cannot be accessed: {0}")]
    Io(String),
    /// `config.toml` is not in the home, which always holds it: no registration removes it.
    #[error("is missing")]
    Missing,
    /// A plugin's source is a file or a symbolic link where a directory must be.
    #[error("is a link or file, not a source directory")]
    NotDirectory,
    /// A source directory holds something other than files and directories, such as a symbolic
    /// link.
    #[error("is not a regular file")]
    NotRegular,
    /// Its name is not valid UTF-8.
    #[error("has a name that is not UTF-8")]
    NotUtf8,
    /// Its name cannot be part of a source path.
    ///
    /// Source paths use `/` as their only separator, so names cannot contain `\\`.
    #[error("has a name that a source path cannot hold")]
    UnsupportedName,
    /// Its content is not UTF-8 text.
    #[error("is not UTF-8 text")]
    NotText,
    /// A `.gitignore` rule cannot be parsed; the text is the parser's message.
    #[error("has an invalid ignore rule: {0}")]
    IgnoreRule(String),
    /// A directory under `plugins/` whose name is not a valid plugin name.
    #[error("is not a plugin name; use {rule}", rule = PluginName::RULE)]
    NotPluginName,
    /// A `.md` file under `profiles/` whose name before `.md` is not a valid profile name.
    #[error("is not <profile>.md; a profile name is {rule}", rule = ProfileName::RULE)]
    NotProfileName,
    /// A file that is registered as text, longer than a registration carries: a file of standing
    /// instructions, or `node/README.md`.
    #[error(
        "is {bytes} bytes long; a file registered as text holds at most {max}",
        max = RegisteredText::MAX_BYTES
    )]
    TooLong {
        /// The file's length in bytes.
        bytes: usize,
    },
    /// A source file, or a unit that is one file, larger than one piece of registered content
    /// may be.
    #[error(
        "is {bytes} bytes; a registered file holds at most {max}",
        max = crate::CONTENT_MAX_BYTES
    )]
    TooLarge {
        /// The file's size in bytes.
        bytes: usize,
    },
    /// `config.toml` cannot be parsed; the text is the parser's message.
    #[error("is not valid TOML: {0}")]
    Toml(String),
    /// A plugin's README has only one marker of its generated section, or both in the wrong order.
    #[error("has incomplete or out-of-order generated README markers")]
    ReadmeMarkers,
}

impl From<RegistryError> for CommonError {
    fn from(error: RegistryError) -> Self {
        match error {
            // The registry stops only where the caller has it stop.
            RegistryError::Stopped => Self::Cancelled,
            error => Self::Registry(error),
        }
    }
}

impl From<StoreError> for CommonError {
    fn from(error: StoreError) -> Self {
        Self::Host(error.into())
    }
}

impl From<InvalidSourcePath> for HostFault {
    fn from(error: InvalidSourcePath) -> Self {
        Self::Other(error.to_string())
    }
}

impl Failed {
    /// What any operation may meet, when that is why this one failed.
    pub fn common(&self) -> Option<&CommonError> {
        match self {
            Self::Apply {
                cause: ApplyFailure::Common(error),
                ..
            }
            | Self::FirstStart(ApplyFailure::Common(error))
            | Self::Start(error)
            | Self::Rename {
                cause: RenameFailure::Common(error),
                ..
            }
            | Self::Rewind {
                cause: RewindFailure::Common(error),
                ..
            }
            | Self::Scaffold {
                cause: ScaffoldFailure::Common(error),
                ..
            }
            | Self::History(HistoryFailure::Common(error))
            | Self::Status(error) => Some(error),
            Self::Apply { .. }
            | Self::FirstStart(_)
            | Self::Rename { .. }
            | Self::Rewind { .. }
            | Self::Scaffold { .. }
            | Self::History(_) => None,
        }
    }

    /// The stable classification of why the operation failed.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Apply { cause, .. } | Self::FirstStart(cause) => cause.code(),
            Self::Rename { cause, .. } => cause.code(),
            Self::Rewind { cause, .. } => cause.code(),
            Self::Scaffold { cause, .. } => cause.code(),
            Self::History(cause) => cause.code(),
            Self::Start(error) | Self::Status(error) => error.code(),
        }
    }

    /// Whether the operation offered the control plane a registration, or may have, whose decision
    /// is not known here: it may have been accepted, or may yet be.
    pub fn decision_unknown(&self) -> bool {
        match self.common() {
            Some(CommonError::Registry(error)) => error.decision_unknown(),
            Some(CommonError::Interrupted) => true,
            Some(CommonError::Entry(_) | CommonError::Host(_) | CommonError::Cancelled) | None => {
                false
            }
        }
    }
}

impl CommonError {
    pub(super) fn code(&self) -> &'static str {
        match self {
            Self::Entry(_) | Self::Host(_) => code::TOOL_FAILED,
            Self::Registry(error) => registry_code(error),
            Self::Cancelled => code::CANCELLED,
            Self::Interrupted => code::INTERRUPTED,
        }
    }
}

fn registry_code(error: &RegistryError) -> &'static str {
    match error {
        RegistryError::UnknownPlugin(_)
        | RegistryError::UnknownRegistration { .. }
        | RegistryError::OtherNode { .. } => code::TOOL_INVALID_ARGUMENTS,
        RegistryError::Rejected(_) | RegistryError::NotNext | RegistryError::NodeChanged => {
            code::PLUGIN_REJECTED
        }
        RegistryError::Stopped => code::CANCELLED,
        RegistryError::Control(_)
        | RegistryError::Unobtained(_)
        | RegistryError::FactoryNotShipped(_)
        | RegistryError::NoRollbackTarget
        | RegistryError::Fault(_) => code::TOOL_FAILED,
    }
}

pub(super) fn entry(path: impl Into<PathBuf>, problem: EntryProblem) -> EntryError {
    EntryError {
        path: path.into(),
        problem,
    }
}

pub(super) fn io(path: impl Into<PathBuf>, error: &std::io::Error) -> EntryError {
    entry(path, EntryProblem::Io(error.to_string()))
}
