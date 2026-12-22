//! The owner of what runs on this node: its references and the exports it publishes.
//!
//! It offers registrations to the control plane, and follows through the accepted ones where
//! what the node would then run is admitted.
mod activation;
mod admission;
mod align;
pub use admission::ToolOwner;
pub use align::DeclinedAlignment;
mod catch_up;
pub use catch_up::Behind;
pub(crate) use catch_up::follow_applied;
mod cause;
pub use cause::{Cause, IntentPart, Proposed, Referrer};
mod changes;
pub use changes::{InstructionsChangeKind, PluginChangeKind, SelectedCode, UnitChange};
mod configuration;
mod error;
pub use error::RegistryError;
mod exports;
mod factory;
mod follow;
mod health;
mod history;
pub use history::RegistrationDetails;
mod instructions;
pub use instructions::RegisteredInstructions;
mod intent;
mod node;
pub use node::{
    ActiveNode, NodeConfigurationChange, NodeRegistered, NodeRegistrationRequest,
    RegisteredNodeIntent, RegisteredNodeUnit,
};
mod probe;
mod registration;
mod request;
mod rewind;
mod secrets;
mod settle;
mod startup;
pub use startup::FirstStart;
mod state;
mod status;
mod wiring;

use crate::{
    Channel, ChannelSettings, Clock, CommandEffect, Composer, ComposerOptions, ComposerSettings,
    ControlError, ControlPlane, Credential, Decision, Embedding, Endpoint, Environment, FetchError,
    FetchWait, KernelSettings, LoadError, Loaded, Provider, Runtime, Secrets, SettingsError, Store,
    StoreError, SubmitError, Unobtained,
};
use admission::users;
pub use configuration::{PLUGIN_SETTINGS_TABLE, plugin_settings};
use enco_core::*;
pub(crate) use exports::Failed;
pub use exports::{Active, BoundComposer, Export, Exports};
pub use health::described;
pub use intent::{
    Activation, ChangedBy, CodeSource, FactoryStatus, RegisteredIntent, RegisteredPlugin,
    RegisteredSource, RegistrationBase, Selection,
};
pub use request::{
    ArtifactSource, ConfigurationSource, PluginChange, Registered, RegistrationRequest, Rollback,
};
pub use rewind::{RewindScope, RewindSelection, ScopeError};
use state::State;
pub use status::{
    ConfigStatus, Difference, PluginStatus, RECENT_REGISTRATIONS, RegistryStatus, Running,
    Standing, UnknownNodes, UnservedUse,
};
use std::{collections::BTreeMap, sync::Arc};
use tokio::sync::{Mutex, MutexGuard, watch};
use tokio_util::sync::CancellationToken;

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
    /// Each file of standing instructions in effect on this node, with the registration that
    /// last changed it.
    ///
    /// They are as the registrations this node has followed through left them; which of them
    /// a Round reads is the Round's own matter.
    pub instructions: BTreeMap<InstructionsFile, RegisteredInstructions>,
    /// This node's own registered intent.
    pub node: ActiveNode,
    /// The variables in effect for the processes this node starts: the Space's, with the node's
    /// own laid over them.
    pub environment: Arc<Environment>,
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
    /// The registered behavior a failure is recorded against: the active configuration, the
    /// node's own, and each running plugin's code.
    ///
    /// Trial promotion leaves it unchanged.
    pub(crate) fn active_code(&self) -> ActiveCode {
        ActiveCode {
            configuration: self.config.registration,
            node_configuration: self.node.configuration,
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

impl Registry {
    /// Restore registered behavior; only a registry without a Space registration consumes
    /// initial intent, which `first` prepares.
    ///
    /// `first` gives the Space's first registration, and may have a change to the node's own
    /// intent admitted before it prepares that. Both are checked before either is committed.
    ///
    /// A node that runs nothing yet follows through the accepted registrations before it
    /// starts, and fails when what it would run is not admitted here. One that has followed
    /// before starts on what it ran and then tries to catch up; when it stays behind,
    /// [`RegistryStatus::behind`] says why.
    ///
    /// From here on, until [`Registry::shutdown`], the registry publishes its view again
    /// whenever the open secrets change, and then tries to catch up. The kernel has it try
    /// whenever the control plane applies a new registration here, and
    /// [`Registry::catch_up`] is for whoever asks beyond that.
    pub async fn open<E>(
        deps: RegistryDeps,
        first: impl AsyncFnOnce(&mut FirstStart<'_>) -> Result<RegistrationRequest, E>,
        registry_error: impl Fn(RegistryError) -> E,
    ) -> Result<Arc<Self>, E> {
        configuration::check_owners(&deps.owners).map_err(&registry_error)?;
        let (state, config) = startup::open(&deps, first, &registry_error).await?;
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
        // Nothing stops a start on the way to what the node is to run.
        if let Err(error) = registry.catch_up(&CancellationToken::new()).await {
            tracing::warn!(%error, "this node starts behind the latest registration");
        }
        registry.secrets.start(Arc::downgrade(&registry), secrets);
        Ok(registry)
    }

    /// Stop following the open secrets, and wait until no publication or catch-up that
    /// following started is in progress.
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

/// Keep the artifacts this node runs, those registered code names and those it may come to
/// run, and release the rest.
///
/// It may come to run what an accepted registration it has yet to follow through brought, and
/// what a registration it offered brings while it has not read the decision. Nothing is released
/// when what to keep cannot be read.
async fn retain_artifacts(deps: &RegistryDeps, state: &State) -> Result<(), RegistryError> {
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
    match retain_artifacts(deps, state).await {
        Ok(()) => error,
        Err(cleanup) => StoreError::backend(format!(
            "{error}; releasing unaccepted artifacts also failed: {cleanup}"
        ))
        .into(),
    }
}

/// Cleanup follows committed references; a failure cannot undo their acceptance.
async fn cleanup_artifacts(deps: &RegistryDeps, state: &State) -> Option<String> {
    match retain_artifacts(deps, state).await {
        Ok(()) => None,
        Err(error) => {
            let warning = format!("artifact cleanup: {error}");
            tracing::warn!("{warning}");
            Some(warning)
        }
    }
}
