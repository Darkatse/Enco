//! What one scope registers at one point of its history, and the units of it that are one file.
//!
//! Comparing and rewinding read both scopes through here, so a unit that is one file is handled
//! one way whichever scope holds it. Plugin directories are the Space's alone: what reads them
//! takes the Space's intent out of [`RegisteredScope::Space`].
use super::{DevelopmentError, stored::FileContent};
use enco_core::{InstructionsFile, IntentPath, NodeUnit, RegistrationRef, Scope};
use enco_kernel::{RegisteredIntent, RegisteredNodeIntent, Registry};
use std::collections::BTreeMap;

/// One unit of intent that is a single file in the home.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum FileUnit {
    /// The Space's `config.toml`.
    Configuration,
    /// A file of the Space's standing instructions.
    Instructions(InstructionsFile),
    /// A unit of the node's own intent.
    Node(NodeUnit),
}

impl From<FileUnit> for IntentPath {
    fn from(unit: FileUnit) -> Self {
        match unit {
            FileUnit::Configuration => Self::Configuration,
            FileUnit::Instructions(file) => Self::Instructions(file),
            FileUnit::Node(unit) => Self::Node(unit),
        }
    }
}

/// What one scope registers at one point of its history: the latest, or one registration.
#[derive(Clone)]
pub(super) enum RegisteredScope {
    /// What the Space registers.
    Space(RegisteredIntent),
    /// What this node registers of its own intent.
    Node(RegisteredNodeIntent),
}

impl RegisteredScope {
    /// What `scope` currently registers.
    pub(super) async fn latest(
        registry: &Registry,
        scope: Scope,
    ) -> Result<Self, DevelopmentError> {
        Ok(match scope {
            Scope::Space => Self::Space(registry.registered_intent(None).await?),
            Scope::Node => Self::Node(registry.node_intent(None).await?),
        })
    }

    /// What `registration` accepted, in its scope.
    pub(super) async fn at(
        registry: &Registry,
        registration: &RegistrationRef,
    ) -> Result<Self, DevelopmentError> {
        Ok(match registration {
            RegistrationRef::Space(id) => Self::Space(registry.registered_intent(Some(*id)).await?),
            RegistrationRef::Node(id) => Self::Node(registry.node_intent(Some(id)).await?),
        })
    }

    /// Which scope these registered units belong to.
    pub(super) fn scope(&self) -> Scope {
        match self {
            Self::Space(_) => Scope::Space,
            Self::Node(_) => Scope::Node,
        }
    }

    /// The registration this state reflects; none before the scope's first registration.
    pub(super) fn registration(&self) -> Result<Option<RegistrationRef>, DevelopmentError> {
        Ok(match self {
            Self::Space(intent) => Some(intent.accepted()?.id.into()),
            Self::Node(intent) => intent.registration.clone().map(Into::into),
        })
    }

    /// Every single-file unit this registration holds, named by address or inline text.
    pub(super) fn files(&self) -> Result<BTreeMap<FileUnit, FileContent>, DevelopmentError> {
        let mut files = BTreeMap::new();
        match self {
            Self::Space(intent) => return space_files(intent),
            Self::Node(intent) => {
                if let (Some(registration), Some(held)) =
                    (&intent.registration, &intent.configuration)
                {
                    files.insert(
                        FileUnit::Node(NodeUnit::Configuration),
                        FileContent::Stored {
                            registration: registration.clone().into(),
                            source: held.content.source,
                        },
                    );
                }
                if let Some(held) = &intent.instructions {
                    files.insert(
                        FileUnit::Node(NodeUnit::Instructions),
                        FileContent::instructions(&held.content),
                    );
                }
            }
        }
        Ok(files)
    }
}

/// Every single-file unit the Space's `intent` holds, named by address or inline text.
pub(super) fn space_files(
    intent: &RegisteredIntent,
) -> Result<BTreeMap<FileUnit, FileContent>, DevelopmentError> {
    let accepted = intent.accepted()?;
    let configuration = FileContent::Stored {
        registration: accepted.id.into(),
        source: accepted.configuration.content.source,
    };
    let instructions = intent.instructions.iter().map(|(file, registered)| {
        let text = FileContent::instructions(&registered.content);
        (FileUnit::Instructions(file.clone()), text)
    });
    Ok(std::iter::once((FileUnit::Configuration, configuration))
        .chain(instructions)
        .collect())
}
