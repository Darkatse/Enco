//! Why an explicit registry operation could not complete.
use super::*;

/// An explicit registry operation could not complete.
#[derive(Debug, Clone, thiserror::Error)]
pub enum RegistryError {
    /// No registration exists yet; only bootstrap preparation may use an empty baseline.
    #[error("no registration has been accepted")]
    NoRegistrations,
    /// Recorded facts cannot form a complete accepted view.
    #[error("registered facts are inconsistent: {0}")]
    Intent(String),
    /// A durable operation failed.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// This node has no decision of the control plane on a registration.
    #[error(transparent)]
    Control(#[from] ControlError),
    /// Component bytes this node lacks were obtained from no other member.
    #[error(transparent)]
    Unobtained(#[from] Unobtained),
    /// A stored factory identity differs from the host's reserved identity.
    #[error("registry records a different identity for factory plugin {0}")]
    FactoryIdentity(PluginName),
    /// No registered plugin matches this name.
    #[error("unknown plugin {0}")]
    UnknownPlugin(PluginName),
    /// The intent is rejected; each cause names the part it concerns.
    #[error("rejected: {}", .0.iter().map(ToString::to_string).collect::<Vec<_>>().join("; "))]
    Rejected(Vec<Cause>),
    /// A registration request supplied no change.
    #[error("registration request has no changes")]
    EmptyRequest,
    /// Factory intent was requested for a name the host does not reserve.
    #[error("{0} is not a factory plugin")]
    NotFactory(PluginName),
    /// Removal was requested for a host-reserved name; factory intent replaces source instead.
    #[error("factory plugin {0} cannot be removed; register factory intent")]
    FactoryRemoval(PluginName),
    /// A registration gives a plugin this host's factory code, and this host ships none for it.
    #[error("this host ships no factory code for plugin {0}, which a registration follows")]
    FactoryNotShipped(PluginName),
    /// No generation has this identity.
    #[error("unknown generation: {0}")]
    UnknownGeneration(GenerationId),
    /// No accepted change has this structural position.
    #[error("unknown registration {registration} (latest: {latest})")]
    UnknownRegistration {
        /// Requested position.
        registration: RegistrationId,
        /// Latest accepted position.
        latest: RegistrationId,
    },
    /// The registration is of another node's own intent, which only that node holds.
    #[error(
        "{registration} is a registration of node {}'s own intent, which only that node holds; this node is {node}",
        registration.node
    )]
    OtherNode {
        /// The registration asked for.
        registration: NodeRegistrationRef,
        /// This node's name.
        node: NodeName,
    },
    /// This node has no registration of its own with this number.
    #[error(
        "unknown registration {registration} ({})",
        latest.as_ref().map_or_else(
            || "this node has registered no intent of its own".to_owned(),
            |latest| format!("latest: {latest}")
        )
    )]
    UnknownNodeRegistration {
        /// The registration asked for.
        registration: NodeRegistrationRef,
        /// The latest of this node's own registrations; none before its first.
        latest: Option<NodeRegistrationRef>,
    },
    /// Registered kernel settings cannot be interpreted by this host.
    #[error("configuration: {0}")]
    Config(SettingsError),
    /// This node's own registered configuration cannot be interpreted by this host.
    #[error("{file}: {0}", file = NodeUnit::Configuration)]
    NodeConfig(SettingsError),
    /// No initial document is available for the first configuration registration.
    #[error("initial configuration unavailable: {0}")]
    Bootstrap(String),
    /// The host composition assigns a table to more than one owner.
    #[error("table {0} has multiple owners")]
    TableOwner(String),
    /// No accepted change remains to roll back.
    #[error("no registration can be rolled back")]
    NoRollbackTarget,
    /// The active code or target health changed while the target was prepared.
    #[error("{0}: the registry changed while preparing; retry")]
    Conflict(String),
    /// The operation was told to stop, and stopped before it wrote anything.
    #[error("stopped before anything was written")]
    Stopped,
}

/// A serialized result that carries a failure carries its message.
impl serde::Serialize for RegistryError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl From<SubmitError> for RegistryError {
    fn from(error: SubmitError) -> Self {
        match error {
            SubmitError::Control(error) => Self::Control(error),
            SubmitError::Store(error) => Self::Store(error),
        }
    }
}

impl From<FetchError> for RegistryError {
    fn from(error: FetchError) -> Self {
        match error {
            FetchError::Unobtained(error) => Self::Unobtained(error),
            FetchError::Store(error) => Self::Store(error),
        }
    }
}

impl RegistryError {
    /// Whether the failure is a registration the control plane took, or may have taken, whose
    /// decision is not known here.
    pub fn decision_unknown(&self) -> bool {
        matches!(self, Self::Control(error) if error.effect() == CommandEffect::Unknown)
    }

    /// Whether the failure happened across the Space while this node's own store is whole.
    pub fn is_space_failure(&self) -> bool {
        matches!(self, Self::Control(_) | Self::Unobtained(_))
    }
}
