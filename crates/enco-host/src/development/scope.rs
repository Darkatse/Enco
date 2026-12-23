//! What one scope registers at one point of its history, and the units of it that are one file.
//!
//! Comparing and rewinding read both scopes through here, so a unit that is one file is handled
//! one way whichever scope holds it. Plugin directories are the Space's alone: what reads them
//! takes the Space's intent out of [`RegisteredScope::Space`].
use super::{DevelopmentError, stored::FileContent};
use enco_core::{IntentPath, NodeUnit, RegistrationRef, Scope};
use enco_kernel::{RegisteredIntent, RegisteredNodeIntent, Registry};
use std::collections::BTreeMap;

/// What a registration holds of each unit that is one file, by the unit's path.
pub(super) type Files = BTreeMap<IntentPath, FileContent>;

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
    pub(super) fn files(&self) -> Result<Files, DevelopmentError> {
        match self {
            Self::Space(intent) => space_files(intent),
            Self::Node(intent) => Ok(node_files(intent)),
        }
    }
}

/// Every single-file unit the node's own `intent` holds, named by address or inline text.
pub(super) fn node_files(intent: &RegisteredNodeIntent) -> Files {
    let registration = intent.registration.clone();
    let configuration = registration.zip(intent.configuration.as_ref());
    let configuration = configuration.map(|(registration, held)| {
        let original = FileContent::Stored {
            registration: registration.into(),
            source: held.content.source,
        };
        (IntentPath::Node(NodeUnit::Configuration), original)
    });
    let instructions = intent.instructions.as_ref().map(|held| {
        let text = FileContent::instructions(&held.content);
        (IntentPath::Node(NodeUnit::Instructions), text)
    });
    configuration.into_iter().chain(instructions).collect()
}

/// Every single-file unit the Space's `intent` holds, named by address or inline text.
pub(super) fn space_files(intent: &RegisteredIntent) -> Result<Files, DevelopmentError> {
    let accepted = intent.accepted()?;
    let configuration = FileContent::Stored {
        registration: accepted.id.into(),
        source: accepted.configuration.content.source,
    };
    let instructions = intent.instructions.iter().map(|(file, registered)| {
        let text = FileContent::instructions(&registered.content);
        (IntentPath::Instructions(file.clone()), text)
    });
    Ok(std::iter::once((IntentPath::Configuration, configuration))
        .chain(instructions)
        .collect())
}
