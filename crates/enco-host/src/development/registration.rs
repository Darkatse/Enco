//! Every management entry prepares content here, then offers it to the registry.
//!
//! The home is read first, as a whole. The node's own intent is then one registration, which
//! the node commits by itself; the Space's is another, offered after it.
use super::{
    BuildFailure, BuildResult, CommonError, Development, EntryError, Failed, check_cancelled,
    home::{Against, registered},
    intent::{Change, Prepared},
    node::NodeUnits,
};
use crate::store::HomeBaselines;
use enco_core::{CallId, Initiator, IntentPath, PluginName, RegistrationId, RegistrationRef, code};
use enco_kernel::{
    ChangedBy, FetchWait, FirstStart, NodeRegistered, PluginRequest, Registered, RegisteredIntent,
    RegistrationDecision, RegistrationRequest, Registry, RegistryDeps, RegistryError, Startup,
    Store,
};
use serde::Serialize;
use std::{collections::BTreeMap, sync::Arc};
use tokio_util::sync::CancellationToken;

/// The result of an apply: what each scope registered, and what each build did.
///
/// The node's own intent is registered first and by itself, so the two registrations do not
/// stand or fall together.
#[derive(Serialize)]
pub struct Applied {
    /// The registration of the node's own intent; absent when its units are as registered.
    pub node: Option<NodeRegistered>,
    /// What it did for the Space's intent; its case is a key of its own in JSON.
    #[serde(flatten)]
    pub space: SpaceResult,
    /// One result for each plugin source that differs from what is registered or is built again
    /// for this host's SDK; unchanged sources are skipped.
    pub builds: Vec<BuildResult>,
    /// Plugin directories or configuration files whose bytes changed but whose meaning did not,
    /// as when only a comment was edited; they stay unregistered.
    ///
    /// Standing instructions are never among them: their bytes are their meaning.
    pub text_only: Vec<IntentPath>,
}

/// What an apply did for the Space's intent.
#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SpaceResult {
    /// It registered what the home changes.
    Registered(Box<Registered>),
    /// Nothing differs from what is registered, so the node tried to move to the latest
    /// registration again.
    Unchanged {
        /// Why this node does not run that one; absent when it does. In JSON it is the reason's
        /// message.
        unfollowed: Option<RegistryError>,
    },
}

impl SpaceResult {
    /// The registration it made, if it made one.
    pub fn registered(&self) -> Option<&Registered> {
        match self {
            Self::Registered(registered) => Some(registered),
            Self::Unchanged { .. } => None,
        }
    }
}

/// Why registering the home failed.
#[derive(Debug)]
pub enum ApplyFailure {
    /// Entries of the home cannot be used as they are; nothing was compared or built.
    Unusable(Vec<EntryError>),
    /// Plugins did not build; every one that did not is here.
    BuildsFailed(BTreeMap<PluginName, BuildFailure>),
    /// Registered sources disappeared while new directories appeared; a rename is ambiguous.
    AmbiguousRename {
        /// Registered plugins whose directories are gone.
        missing: Vec<PluginName>,
        /// Directories under `plugins/` that no registration has.
        added: Vec<PluginName>,
        /// The latest registration, from which the missing directories can be restored.
        latest: RegistrationId,
    },
    /// Some units in the home hold unregistered changes while a later registration changed them
    /// since the home last followed them.
    Conflicted {
        /// Every conflicting unit with the registration that changed it.
        conflicts: Vec<UnitConflict>,
        /// The latest registration accepted, to which the conflicting units can be discarded.
        latest: RegistrationId,
    },
    /// What any operation may meet.
    Common(CommonError),
}

/// One unit in the home that holds unregistered changes while another registration changed it
/// since the home last followed it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UnitConflict {
    /// The configuration file, plugin directory or instructions file that conflicts.
    pub path: IntentPath,
    /// Which accepted registration last changed the unit, and who offered it.
    #[serde(flatten)]
    pub changed_by: ChangedBy,
}

impl ApplyFailure {
    pub(super) fn code(&self) -> &'static str {
        match self {
            Self::Unusable(_) | Self::BuildsFailed(_) => code::TOOL_FAILED,
            Self::AmbiguousRename { .. } | Self::Conflicted { .. } => code::PLUGIN_REJECTED,
            Self::Common(error) => error.code(),
        }
    }
}

impl<E: Into<CommonError>> From<E> for ApplyFailure {
    fn from(error: E) -> Self {
        Self::Common(error.into())
    }
}

impl Development {
    /// Start on what is registered, or register the home first when nothing is, then bring the
    /// names this host reserves and the home into step.
    pub async fn open(&self, deps: RegistryDeps) -> Result<Arc<Registry>, Box<Failed>> {
        let _operation = self.operation.lock().await;
        let cancel = CancellationToken::new();
        let not_started = |error| Box::new(Failed::Start(error));
        let registry = match Registry::open(deps).await {
            Ok(Startup::Running(registry)) => registry,
            Ok(Startup::First(first)) => {
                let registered = self.register_first(first, &cancel).await;
                registered.map_err(|cause| Box::new(Failed::FirstStart(cause)))?
            }
            Err(error) => return Err(not_started(error.into())),
        };
        let in_step = self.bring_into_step(&registry, &cancel).await;
        in_step.map_err(not_started)?;
        Ok(registry)
    }

    /// Register the names this host reserves that no registration has given code, and have the
    /// home follow the latest registration.
    async fn bring_into_step(
        &self,
        registry: &Registry,
        cancel: &CancellationToken,
    ) -> Result<(), CommonError> {
        // The registration may not come about while this node is whole: the registry rejects
        // it, what this node would then run cannot be put together here, another node's
        // registration came first, or no decision on it reached this node. The names then stay
        // unregistered as far as this node knows, the node starts, the status reports them, and
        // the next apply carries them. A fault of the registry stops startup, as any other does.
        match self.name_reserved(registry, cancel).await {
            Ok(()) => {}
            Err(CommonError::Registry(error)) if !matches!(error, RegistryError::Fault(_)) => {
                tracing::warn!(%error, "the names this host reserves were not registered");
            }
            Err(error) => return Err(error),
        }
        self.follow_home(registry, FetchWait::ForUnreached, cancel)
            .await
    }

    /// Register what the home holds as the first registrations of a new Space, and start on them.
    async fn register_first(
        &self,
        mut first: Box<FirstStart>,
        cancel: &CancellationToken,
    ) -> Result<Arc<Registry>, ApplyFailure> {
        let baseline = first.baseline()?;
        // Nothing is registered yet, so the home has followed nothing either.
        let against = Against::new(HomeBaselines::new(), &baseline);
        let units = self.units(&against).await.map_err(ApplyFailure::Unusable)?;
        let own = first.node_intent();
        let (own, _text_only) = self.node_request(units.node, &own, Initiator::Host).await?;
        if let Some(own) = own {
            first.plan_node_intent(own)?;
        }
        let unbuilt = self.space_changes(units.space, &against, cancel).await?;
        let environment = first.environment_with(unbuilt.configuration())?;
        let prepared = self.build_changed(unbuilt, environment, cancel).await?;
        let units = prepared.units();
        let request = self.request(&baseline, prepared, Initiator::Host).await?;
        let registry = first.register(request).await?;
        // The Space was founded with this registration just now, so it is the latest.
        self.record_registered(&registry, units, None).await;
        Ok(registry)
    }

    /// Register the names this host reserves that no registration has given code, without
    /// reading the home.
    ///
    /// A name enters by registration; the bytes of the names already registered are aligned by
    /// the registry. A node with no name to register offers nothing.
    async fn name_reserved(
        &self,
        registry: &Registry,
        cancel: &CancellationToken,
    ) -> Result<(), CommonError> {
        let baseline = registry.registered_intent(None).await?;
        let prepared = Prepared {
            plugins: unregistered(&baseline),
            ..Prepared::default()
        };
        if !prepared.changed() {
            return Ok(());
        }
        let request = self.request(&baseline, prepared, Initiator::Host).await?;
        self.register(registry, request, cancel).await.map(drop)
    }

    /// Register what the home holds beyond what is registered: the node's own intent first, then
    /// the Space's.
    ///
    /// Nothing is registered while an entry of the home cannot be used as it is. A registration
    /// of the node's own intent stands by itself: what is then built and checked for the
    /// Space's already runs with it, and it stays when the Space's fails, which the failure
    /// says.
    pub async fn apply(
        &self,
        registry: &Registry,
        initiator: Initiator,
        cancel: &CancellationToken,
    ) -> Result<Applied, Box<Failed>> {
        let _operation = self.operation.lock().await;
        let mut node = None;
        let applied = async {
            check_cancelled(cancel)?;
            self.follow_home(registry, FetchWait::Never, cancel).await?;
            let latest = registry.registered_intent(None).await?;
            let against = self.against(&latest).await?;
            let units = self.units(&against).await.map_err(ApplyFailure::Unusable)?;
            let own = self.register_node(registry, units.node, initiator.clone());
            let (own, mut text_only) = own.await?;
            node = own;
            let unbuilt = self.space_changes(units.space, &against, cancel).await?;
            // The variables in effect now hold what the node registered for itself just above.
            let environment = registry.environment_with(unbuilt.configuration())?;
            let mut prepared = self.build_changed(unbuilt, environment, cancel).await?;
            let builds = std::mem::take(&mut prepared.builds);
            text_only.append(&mut prepared.text_only);
            let space = self.register_space(registry, prepared, &against, initiator, cancel);
            Ok((space.await?, builds, text_only))
        };
        match applied.await {
            Ok((space, builds, text_only)) => Ok(Applied {
                node,
                space,
                builds,
                text_only,
            }),
            Err(cause) => Err(Box::new(Failed::Apply { node, cause })),
        }
    }

    /// What the apply that `call` asked for had registered when Enco stopped in the middle of it,
    /// the node's own registration first.
    ///
    /// It fails as interrupted when it is not known whether the Space's intent was registered.
    pub async fn interrupted_apply(
        &self,
        registry: &Registry,
        call: CallId,
    ) -> Result<Vec<RegistrationRef>, Box<Failed>> {
        let node = registry.node_registration_by(call).await;
        match registration_by(registry, call).await {
            Ok(space) => {
                let own = node.map(|own| own.registration.into());
                Ok(own.into_iter().chain([space.into()]).collect())
            }
            Err(cause) => Err(Box::new(Failed::Apply {
                node,
                cause: cause.into(),
            })),
        }
    }

    /// Register the node's own intent as `units` hold it, when it differs from what the node
    /// registers.
    ///
    /// The units whose bytes alone changed are returned beside the registration. It reads this
    /// node's facts alone, so it does not wait for the control plane.
    async fn register_node(
        &self,
        registry: &Registry,
        units: NodeUnits,
        initiator: Initiator,
    ) -> Result<(Option<NodeRegistered>, Vec<IntentPath>), CommonError> {
        let baseline = registry.node_intent(None).await?;
        let (request, text_only) = self.node_request(units, &baseline, initiator).await?;
        let registered = match request {
            Some(request) => Some(registry.register_node_intent(request).await?),
            None => None,
        };
        Ok((registered, text_only))
    }

    /// Register what `prepared` changes of the Space's intent.
    ///
    /// A registration takes this node through the latest registration by itself. With nothing
    /// to register, the node tries to move there all the same: when it stays behind, what
    /// keeps it may have changed outside the home.
    async fn register_space(
        &self,
        registry: &Registry,
        prepared: Prepared,
        against: &Against<'_>,
        initiator: Initiator,
        cancel: &CancellationToken,
    ) -> Result<SpaceResult, CommonError> {
        check_cancelled(cancel)?;
        if !prepared.changed() {
            let unfollowed = match registry.catch_up(cancel).await {
                Ok(()) => None,
                Err(stopped @ RegistryError::Stopped) => return Err(stopped.into()),
                Err(reason) => Some(reason),
            };
            return Ok(SpaceResult::Unchanged { unfollowed });
        }
        let units = prepared.units();
        let request = self.request(against.intent(), prepared, initiator).await?;
        let registered = self.register(registry, request, cancel).await?;
        let accepted = Some(registered.registration.id);
        self.record_registered(registry, units, accepted).await;
        Ok(SpaceResult::Registered(Box::new(registered)))
    }

    /// Record as this node's baseline what `accepted`, a registration this node offered, holds
    /// of the `units` it changed; none is the latest.
    ///
    /// The home gave those units their content, so nothing is read from it again: a file saved
    /// while the registration was on its way stays a draft. The registration stands either way;
    /// a baseline not recorded here is recorded by the next pass of home following, while the
    /// home still holds what it gave.
    async fn record_registered(
        &self,
        registry: &Registry,
        units: Vec<IntentPath>,
        accepted: Option<RegistrationId>,
    ) {
        let recorded = async {
            let held = registered(&registry.registered_intent(accepted).await?);
            let baselines = units.into_iter().map(|path| {
                let entry = held.get(&path).copied();
                (path, entry)
            });
            Ok::<_, CommonError>(self.store.set_home_baselines(baselines.collect()).await?)
        };
        if let Err(error) = recorded.await {
            tracing::error!(%error, "the baseline of the units registered was not recorded");
        }
    }

    pub(super) async fn register(
        &self,
        registry: &Registry,
        request: RegistrationRequest,
        cancel: &CancellationToken,
    ) -> Result<Registered, CommonError> {
        check_cancelled(cancel)?;
        let registered = registry.register(request).await?;
        // The registration stands either way; the manual follows the registry and retries.
        if let Err(error) = self.manual.write(registry).await {
            tracing::error!(%error, "manual not rewritten after a registration");
        }
        Ok(registered)
    }

    /// Persist the prepared sources and configuration, and name them in one request with the
    /// changed instructions, whose text the request carries.
    pub(super) async fn request(
        &self,
        baseline: &RegisteredIntent,
        prepared: Prepared,
        initiator: Initiator,
    ) -> Result<RegistrationRequest, CommonError> {
        if let Some(configuration) = &prepared.configuration {
            self.store.put_blob(&configuration.bytes).await?;
        }
        let mut plugins = std::collections::BTreeMap::new();
        for (name, change) in prepared.plugins {
            let change = match change {
                Change::Code {
                    artifact,
                    sdk,
                    tree,
                } => PluginRequest::Code {
                    tree: tree.store(self.store.as_ref()).await?,
                    sdk,
                    artifact,
                },
                Change::Factory => PluginRequest::Factory,
                Change::Remove => PluginRequest::Remove,
                Change::Rename(to) => PluginRequest::Rename(to),
            };
            plugins.insert(name, change);
        }
        Ok(RegistrationRequest {
            initiator,
            base: baseline.registration(),
            configuration: prepared.configuration.map(|input| input.content),
            plugins,
            instructions: prepared.instructions,
        })
    }
}

/// The registration of the Space's intent that `call` made before Enco stopped in the middle of it,
/// or why none is known to stand.
pub(super) async fn registration_by(
    registry: &Registry,
    call: CallId,
) -> Result<RegistrationId, CommonError> {
    match registry.registration_decision(call).await {
        Ok(Some(RegistrationDecision::Accepted { registration })) => Ok(registration),
        Ok(Some(RegistrationDecision::NotNext)) => Err(RegistryError::NotNext.into()),
        Ok(None) => Err(CommonError::Interrupted),
        // What cannot be read is not known either.
        Err(error) => {
            tracing::error!(%error, %call, "the decision on an interrupted call was not read");
            Err(CommonError::Interrupted)
        }
    }
}

/// Following the host for each name it reserves that no registration has given code.
fn unregistered(intent: &RegisteredIntent) -> BTreeMap<PluginName, Change> {
    intent
        .plugins
        .iter()
        .filter(|(_, plugin)| plugin.unregistered_factory())
        .map(|(name, _)| (name.clone(), Change::Factory))
        .collect()
}
