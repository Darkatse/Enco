//! Content offered to the registry; filesystem and build choices belong to the host.
use super::*;

/// One intentional change. All supplied parts are accepted or rejected together.
#[derive(Clone)]
pub struct RegistrationRequest {
    /// Caller responsible for this change.
    pub initiator: Initiator,
    /// Last accepted registration used to prepare the request; absent only on first boot.
    pub base: Option<RegistrationId>,
    /// A changed configuration document, or the initial document at startup.
    pub configuration: Option<Configuration>,
    /// Code, removal and name changes keyed by their user-facing names.
    pub plugins: BTreeMap<PluginName, PluginRequest>,
    /// The standing instructions that changed: each file's new text, or none to remove it.
    pub instructions: InstructionsChanges,
}

/// What a registration is asked to do to one plugin.
#[derive(Clone)]
pub enum PluginRequest {
    /// Follow the host's factory code, for a plugin without a source directory.
    Factory,
    /// Run the component a source directory was built into.
    Code {
        /// Content address of the directory's files, which the host has stored.
        tree: ContentHash,
        /// Content address of the SDK the directory was built with.
        sdk: ContentHash,
        /// The component it was built into, offered for validation.
        artifact: ArtifactSource,
    },
    /// Remove the identity associated with the registered source name.
    Remove,
    /// Change a registered name without changing code or settings.
    ///
    /// A configuration that comes with it holds the plugin's settings, the same ones, under the
    /// new name.
    Rename(PluginName),
}

/// Newly built bytes or a content address already known to the store.
#[derive(Clone)]
pub enum ArtifactSource {
    /// Fresh component bytes, written to the store when the registration is offered.
    Bytes(Vec<u8>),
    /// The address of a component the store retains.
    Stored(ContentHash),
}

impl ArtifactSource {
    /// Address the offered code without loading it or changing retention.
    pub fn hash(&self) -> ContentHash {
        match self {
            Self::Bytes(bytes) => ContentHash::of(bytes),
            Self::Stored(hash) => *hash,
        }
    }
}

/// The result of one accepted registration, with the evidence gathered before acceptance.
#[derive(serde::Serialize)]
pub struct Registered {
    /// The accepted registration.
    pub registration: Registration,
    /// What it changed, with the code it selected as it stands on this node once the node tried
    /// to follow through it; registration history describes it the same way.
    pub changes: Vec<UnitChange>,
    /// Calls which verified new endpoint uses.
    pub probes: Vec<Probe>,
    /// Why this node does not run the registration yet, when it could not follow through it;
    /// in JSON, its message.
    ///
    /// The registration stands. [`Registry::catch_up`] says when the node tries again.
    pub unfollowed: Option<RegistryError>,
    /// Post-commit cleanup errors; the registration has already been accepted.
    pub warnings: Vec<String>,
}

/// A completed owner rollback, which may stop plugins when no recoverable code remains.
///
/// It undoes one follow of this node, which may have passed several registrations at once.
#[derive(serde::Serialize)]
pub struct Rollback {
    /// The registration this node had followed through before the follow, to whose references
    /// it returns where the follow was still in effect.
    pub since: RegistrationId,
    /// The registration the undone follow went through.
    pub registration: RegistrationId,
    /// This node's references to the plugins it restored, as they stand once the node settled:
    /// one may have moved on to this host's factory code.
    pub plugins: Vec<PluginRecord>,
    /// Configuration activated by the rollback, when it changed.
    pub configuration: Option<RegistrationId>,
    /// Post-commit cleanup errors; the recovered references are already active.
    pub warnings: Vec<String>,
}
