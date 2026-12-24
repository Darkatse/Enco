//! Why an explicit registry operation could not complete.
use super::*;

/// An explicit registry operation could not complete.
///
/// Its message is the one text of the failure, wherever it is read: a clause that whoever shows
/// it puts in a sentence.
#[derive(Debug, Clone, thiserror::Error)]
pub enum RegistryError {
    /// This node does not take an intent, offered or registered; each cause names the part it
    /// concerns.
    #[error("rejected: {}", Cause::joined(.0))]
    Rejected(Vec<Cause>),
    /// Another registration was accepted since the one this was prepared on.
    #[error("another change was registered first")]
    NotNext,
    /// What this node runs changed while a move of it was prepared.
    #[error("what this node runs changed meanwhile")]
    NodeChanged,
    /// This node has no decision of the control plane on a registration.
    #[error(transparent)]
    Control(#[from] ControlError),
    /// Component bytes this node lacks were obtained from no other member.
    #[error("this node lacks code it would then run, and no other node gave it{}", .0.unanswered())]
    Unobtained(#[from] Unobtained),
    /// A registration gives a plugin this host's factory code, and this host ships none for it.
    #[error("a registration gives `{0}` this host's factory code, and this host ships none for it")]
    FactoryNotShipped(PluginName),
    /// No registered plugin matches this name.
    #[error("`{0}` is not registered")]
    UnknownPlugin(PluginName),
    /// No registration of the scope has this number.
    #[error("registration {registration} does not exist{}", latest.as_ref().map_or_else(
        || ", nor does any before it".to_owned(),
        |latest| format!("; the latest is registration {latest}"),
    ))]
    UnknownRegistration {
        /// The registration asked for.
        registration: RegistrationRef,
        /// The latest one of its scope; none before the first.
        latest: Option<RegistrationRef>,
    },
    /// The registration is of another node's own intent, which only that node holds.
    #[error(
        "registration {registration} is of node `{}`'s own paths, which only that node holds; this node is `{node}`",
        registration.node
    )]
    OtherNode {
        /// The registration asked for.
        registration: NodeRegistrationRef,
        /// This node's name.
        node: NodeName,
    },
    /// No accepted change remains to roll back.
    #[error("no registration can be rolled back")]
    NoRollbackTarget,
    /// The operation was told to stop, and stopped before it wrote anything.
    #[error("stopped before anything was written")]
    Stopped,
    /// The registry is at fault, or the host that asked it.
    #[error("the plugin registry failed: {0}")]
    Fault(#[from] RegistryFault),
}

/// A fault of the registry or of the host that asked it, which no change of the intent repairs.
#[derive(Debug, Clone, thiserror::Error)]
pub enum RegistryFault {
    /// The store could not read or write.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// Recorded facts cannot form a complete accepted view.
    #[error("registered facts are inconsistent: {0}")]
    Inconsistent(String),
    /// No registration exists yet; only what prepares the first one may read an empty intent.
    #[error("no registration has been accepted")]
    NoRegistrations,
    /// No generation has this identity.
    #[error("unknown generation {0}")]
    UnknownGeneration(GenerationId),
    /// A stored factory identity differs from the host's reserved identity.
    #[error("another identity is registered for the factory plugin `{0}`")]
    FactoryIdentity(PluginName),
    /// The host composition assigns a table to more than one owner.
    #[error("the table `[{0}]` has several owners")]
    TableOwner(String),
    /// A registration request supplied no change.
    #[error("a registration was asked for that changes nothing")]
    EmptyRequest,
    /// Factory intent was requested for a name the host does not reserve.
    #[error("`{0}` is not a factory plugin")]
    NotFactory(PluginName),
    /// Removal was requested for a host-reserved name; factory intent replaces source instead.
    #[error("the factory plugin `{0}` cannot be removed")]
    FactoryRemoval(PluginName),
    /// A rename came with a configuration that holds other settings for the plugin.
    #[error("the settings of the plugin renamed to `{0}` changed with its name")]
    RenameWithSettings(PluginName),
}

/// A serialized result that carries a failure carries its message.
impl serde::Serialize for RegistryError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl From<StoreError> for RegistryError {
    fn from(error: StoreError) -> Self {
        Self::Fault(error.into())
    }
}

impl From<SubmitError> for RegistryError {
    fn from(error: SubmitError) -> Self {
        match error {
            SubmitError::Control(error) => Self::Control(error),
            SubmitError::Store(error) => error.into(),
        }
    }
}

impl From<FetchError> for RegistryError {
    fn from(error: FetchError) -> Self {
        match error {
            FetchError::Unobtained(error) => Self::Unobtained(error),
            FetchError::Store(error) => error.into(),
        }
    }
}

impl RegistryError {
    /// Whether the failure is a registration the control plane took, or may have taken, whose
    /// decision is not known here.
    pub fn decision_unknown(&self) -> bool {
        matches!(self, Self::Control(error) if error.effect() == CommandEffect::Unknown)
    }
}
