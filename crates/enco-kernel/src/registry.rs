//! The owner of what runs on this node: its references and the exports it publishes.
//!
//! It offers registrations to the control plane and follows the accepted ones.
mod activation;
mod admission;
mod align;
pub use admission::ToolOwner;
pub use align::DeclinedAlignment;
mod cause;
pub use cause::{Cause, IntentPart, Proposed, Referrer};
mod configuration;
mod exports;
mod factory;
mod follow;
mod health;
mod history;
pub use history::{
    InitiatingSession, InstructionsChangeKind, PluginChangeKind, RegistrationDetails, SelectedCode,
    UnitChange,
};
mod instructions;
pub use instructions::RegisteredInstructions;
mod intent;
mod probe;
mod registration;
mod request;
mod rewind;
mod secrets;
mod settle;
mod startup;
mod state;
mod status;
mod wiring;

use crate::{
    Channel, ChannelSettings, Clock, Composer, ComposerOptions, ComposerSettings, Credential,
    Decision, Embedding, Endpoint, KernelSettings, LoadError, Loaded, Provider, Runtime, Secrets,
    SettingsError, Store, StoreError,
};
use admission::users;
pub use configuration::{PLUGIN_SETTINGS_TABLE, plugin_settings};
use enco_core::*;
pub(crate) use exports::Failed;
pub use exports::{Active, BoundComposer, Export, Exports};
pub use health::described;
pub use intent::{
    Activation, CodeSource, FactoryStatus, RegisteredIntent, RegisteredPlugin, RegisteredSource,
    RegistrationBase, Selection,
};
pub use request::{
    ArtifactSource, ConfigurationSource, PluginChange, Registered, RegistrationRequest, Rollback,
};
pub use rewind::{RewindScope, RewindSelection, ScopeError};
use state::State;
pub use status::{
    ConfigStatus, Difference, PluginStatus, RECENT_REGISTRATIONS, RegistryStatus, Running,
    Standing, UnservedUse,
};
use std::{collections::BTreeMap, sync::Arc};
use tokio::sync::{Mutex, MutexGuard, watch};

/// Durable registry dependencies assembled by the application.
pub struct RegistryDeps {
    /// Sole persistence port for registry facts and component artifacts.
    pub store: Arc<dyn Store>,
    /// Component compilation and export discovery.
    pub runtime: Arc<dyn Runtime>,
    /// This node's open secrets, which decide whether code that reads them can run here.
    pub secrets: Arc<dyn Secrets>,
    /// Host-reserved identities and embedded bytes.
    pub factory: Vec<FactoryPlugin>,
    /// The factory plugin that composes for profiles naming no composer, and in safe mode.
    pub composer: PluginName,
    /// Host-owned tables and their declaration functions.
    pub owners: Vec<TableOwner>,
    /// Names from the native tool declarations assembled by the composition root.
    pub host_tool_names: Vec<String>,
    /// Native repair tool names required by profiles that request the lifeline.
    pub lifeline: Vec<String>,
    /// Observation time, never generation ordering.
    pub clock: Arc<dyn Clock>,
}

/// A plugin supplied with the host binary.
#[derive(Clone)]
pub struct FactoryPlugin {
    /// Host-reserved routing name.
    pub name: PluginName,
    /// Stable host-assigned identity, independent of component self-description.
    pub id: PluginId,
    /// Component bytes embedded in the host binary, readable for the whole process.
    pub artifact: &'static [u8],
}

/// A host-owned group of tables and its pure declaration function.
pub struct TableOwner {
    /// Top-level tables exclusively owned by this component.
    pub tables: &'static [ConfigTable],
    /// Parse the owned tables and project their configured invocations and node affinities.
    ///
    /// It reads the document alone, so it interprets a registered configuration the same way
    /// whenever it runs; whether the nodes it names are members is admission's to check.
    pub declare: fn(&serde_json::Value, &KernelSettings) -> Result<TableDeclaration, SettingsError>,
}

/// What one owner's tables say beyond their own settings: the invocations they configure, and
/// the nodes their entries name.
#[derive(Default)]
pub struct TableDeclaration {
    /// The configured invocations, which the registry admits.
    pub uses: Vec<Use>,
    /// The `nodes` of each entry that writes them, which a registration checks against the
    /// Space's members.
    pub affinities: Vec<Affinity>,
}

/// The structural unit owned by one configuration declaration.
#[derive(Clone, Copy)]
pub enum ConfigTable {
    /// The table is one configuration section.
    Single(&'static str),
    /// Each named entry is a configuration section.
    Named(&'static str),
}

impl ConfigTable {
    /// Top-level key owned by the declaration.
    pub fn name(self) -> &'static str {
        match self {
            Self::Single(name) | Self::Named(name) => name,
        }
    }
}

/// One configured caller and the invocation it requires.
#[derive(Clone)]
pub struct Use {
    /// Human-readable caller, such as `profile default.reply`.
    pub user: String,
    /// The invocation this caller configures.
    pub target: UseTarget,
}

/// The `nodes` a configuration entry writes, attributed to the entry's table, such as
/// `endpoint.local` or `channel.telegram`.
#[derive(Clone)]
pub struct Affinity {
    /// The entry's table, named by the table's owner.
    pub table: String,
    /// The nodes the entry names.
    pub nodes: Nodes,
}

/// The configured invocation, preserving the facts its actual interface consumes.
#[derive(Clone)]
pub enum UseTarget {
    /// One connection's pure channel mapper and credential bindings.
    Channel {
        /// Connection name in the channel table.
        name: String,
        /// Registered plugin exporting the protocol mapper.
        plugin: PluginName,
        /// Transport parameters and credential names.
        settings: ChannelSettings,
    },
    /// A model service and the behavior its consumer requires.
    Endpoint {
        /// Named service and its invocation parameters.
        endpoint: Endpoint,
        /// Required model interface and behavior.
        need: Need,
    },
    /// A profile's pure composer invocation.
    Composer {
        /// Profile owning these options, used to attribute repair.
        profile: ProfileName,
        /// Plugin and invocation options.
        settings: ComposerSettings,
    },
}

/// The configuration entry a use names, without copying its invocation parameters.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum UseRef {
    /// A named channel connection.
    Channel {
        /// Name in the channel table.
        name: String,
    },
    /// A named model service.
    Endpoint {
        /// Name in the endpoint table.
        endpoint: String,
    },
    /// A profile's composer selection and options.
    Composer {
        /// Name in the profile table.
        profile: ProfileName,
    },
}

impl std::fmt::Display for UseRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Channel { name } => write!(f, "channel {name}"),
            Self::Endpoint { endpoint } => write!(f, "endpoint {endpoint}"),
            Self::Composer { .. } => f.write_str("composer"),
        }
    }
}

/// A use's interface and behavior requirements, shared by wiring checks and real probes.
#[derive(Clone, PartialEq, Eq)]
pub enum Need {
    /// A completion endpoint, optionally with tool definitions.
    Completion {
        /// Whether normal requests include tools.
        tools: bool,
        /// Output budget that normal requests declare.
        max_output_tokens: std::num::NonZeroU32,
        /// Non-text inputs used by these completion calls.
        accepts: std::collections::BTreeSet<Modality>,
    },
    /// Embeddings of the configured width.
    Embedding {
        /// Expected vector width.
        dimensions: std::num::NonZeroUsize,
    },
    /// Typed judgments for host policies.
    Decision,
}

/// The one published snapshot of routing, registered configuration and standing instructions.
pub struct View {
    /// Derived invocation routes.
    pub exports: Exports,
    /// Registered content and parsed kernel tables.
    pub config: ActiveConfig,
    /// The text of each registered file of standing instructions, as the registrations this
    /// node followed left them.
    pub instructions: BTreeMap<InstructionsFile, Instructions>,
}

/// The active configuration generation: registered content plus the declarations derived from it.
///
/// The declarations are those the current host derives. They are private to the registry, so only
/// the registry builds one, from a single evaluation, and the parts cannot drift apart.
#[derive(Clone)]
pub struct ActiveConfig {
    /// Registration that brought the active configuration, which is its identity.
    pub registration: RegistrationId,
    /// Registered document; never read from the intent file during use.
    pub document: serde_json::Value,
    /// Parsed kernel-owned tables.
    pub kernel: KernelSettings,
    /// Configured uses declared by the kernel and the host owners.
    uses: Vec<Use>,
    /// Tables the current host cannot interpret; empty after any intentional registration.
    invalid: Vec<SettingsError>,
    /// Plugin settings requested by this configuration; active plugin content may have rolled back.
    plugins: BTreeMap<PluginName, PluginSettings>,
}

impl View {
    /// The registered behavior a failure is recorded against: the active configuration and each
    /// running plugin's code. Trial promotion leaves it unchanged.
    pub(crate) fn active_code(&self) -> ActiveCode {
        ActiveCode {
            configuration: self.config.registration,
            plugins: self.exports.active_code(),
        }
    }
}

/// Routing is published only after the durable mutation commits, and again whenever this
/// node's open secrets change.
pub struct Registry {
    deps: RegistryDeps,
    state: Mutex<State>,
    views: watch::Sender<Arc<View>>,
    secrets: secrets::Following,
}

/// One completed invocation's verdict, before caller-specific result handling.
pub enum Verdict {
    /// The result passed its interface contract checks, including composer plan binding.
    Ok,
    /// A failed invocation; only attributable plugin faults affect health.
    Failed(Failure),
}

/// A successful real call made while applying configuration.
#[derive(serde::Serialize)]
pub struct Probe {
    /// User whose requirement triggered this call.
    pub user: String,
    /// Endpoint that was checked.
    pub endpoint: String,
}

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
    /// Registered kernel settings cannot be interpreted by this host.
    #[error("configuration: {0}")]
    Config(SettingsError),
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
}

impl Registry {
    /// Restore registered behavior; only an empty registry consumes initial intent.
    ///
    /// From here on, the registry publishes its view again whenever the open secrets change,
    /// until [`Registry::shutdown`].
    pub async fn open<E, F>(
        deps: RegistryDeps,
        bootstrap: impl FnOnce(RegisteredIntent) -> F,
        registry_error: impl Fn(RegistryError) -> E,
    ) -> Result<Arc<Self>, E>
    where
        F: std::future::Future<Output = Result<RegistrationRequest, E>>,
    {
        configuration::check_owners(&deps.owners).map_err(&registry_error)?;
        let (state, config) = startup::open(&deps, bootstrap, &registry_error).await?;
        // Subscribed before the first view reads the set, so no change after it is missed.
        let mut secrets = deps.secrets.subscribe();
        let open = secrets.borrow_and_update().clone();
        let view = state.view(config, &deps, open).map_err(&registry_error)?;
        let (views, _) = watch::channel(Arc::new(view));
        let registry = Arc::new(Self {
            deps,
            state: Mutex::new(state),
            views,
            secrets: secrets::Following::default(),
        });
        registry.secrets.start(Arc::downgrade(&registry), secrets);
        Ok(registry)
    }

    /// Stop following the open secrets, and wait until no publication is in progress.
    ///
    /// The view stays as last published.
    pub async fn shutdown(&self) -> Result<(), tokio::task::JoinError> {
        self.secrets.stop().await
    }

    /// Read an immutable view without retaining a watch borrow.
    pub fn view(&self) -> Arc<View> {
        self.views.borrow().clone()
    }

    pub(crate) fn host_tool_names(&self) -> &[String] {
        &self.deps.host_tool_names
    }

    /// Each component follows changes at its own ownership boundary.
    pub fn subscribe(&self) -> watch::Receiver<Arc<View>> {
        self.views.subscribe()
    }

    /// Publish the view of committed facts; facts that cannot form one are reported, not hidden.
    ///
    /// The view is a function of the state and of the secrets open now: its configuration is
    /// the one the node's reference names, evaluated again only when that is not the one
    /// already published.
    fn publish(&self, state: &mut State) -> Result<(), RegistryError> {
        state.release();
        let config = self.running_config(state)?;
        let view = state.view(config, &self.deps, self.deps.secrets.current())?;
        self.views.send_replace(Arc::new(view));
        Ok(())
    }

    /// The configuration the node's reference names, as this host runs it: the published one
    /// while it is that one, else evaluated again.
    fn running_config(&self, state: &State) -> Result<ActiveConfig, RegistryError> {
        let published = self.view();
        if state.node.configuration == Some(published.config.registration) {
            return Ok(published.config.clone());
        }
        configuration::active(&self.deps, state)?
            .ok_or_else(|| RegistryError::Intent("no configuration runs on this node".into()))
    }
}

fn rejected(cause: Cause) -> RegistryError {
    RegistryError::Rejected(vec![cause])
}

/// Keep the artifacts this node runs or may come to run, and release the rest.
///
/// It may come to run what an accepted registration it has yet to follow brought, and what a
/// registration it offered brings while the control plane has not decided it. Nothing is
/// released when a reference does not resolve.
async fn retain_referenced(deps: &RegistryDeps, state: &State) -> Result<(), RegistryError> {
    let mut retained = state.retained_artifacts()?;
    let unfollowed = deps.store.unfollowed().await?;
    retained.extend(
        unfollowed
            .iter()
            .flat_map(Registration::generations)
            .filter_map(GenerationRecord::artifact),
    );
    Ok(deps.store.retain_artifacts(&retained).await?)
}

/// Failed durable writes leave the previous references authoritative for artifact retention.
async fn cleanup_failed_write(
    deps: &RegistryDeps,
    state: &State,
    error: RegistryError,
) -> RegistryError {
    match retain_referenced(deps, state).await {
        Ok(()) => error,
        Err(cleanup) => StoreError::Backend(format!(
            "{error}; releasing unaccepted artifacts also failed: {cleanup}"
        ))
        .into(),
    }
}

/// Cleanup follows committed references; a failure cannot undo their acceptance.
async fn cleanup_artifacts(deps: &RegistryDeps, state: &State) -> Option<String> {
    match retain_referenced(deps, state).await {
        Ok(()) => None,
        Err(error) => {
            let warning = format!("artifact cleanup: {error}");
            tracing::warn!("{warning}");
            Some(warning)
        }
    }
}
