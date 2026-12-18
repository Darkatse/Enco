//! Every management entry prepares content here, then offers it to the registry.
//!
//! The home is read first, as a whole. The node's own intent is then one registration, which
//! the node commits by itself; the Space's is another, offered after it.
use super::{
    Applied, Development, DevelopmentError, Failed, Operation, check_cancelled,
    home::SpaceUnits,
    intent::{Change, NodeEnvironment, Prepared},
    node::NodeUnits,
};
use enco_core::{Initiator, IntentPath, PluginName};
use enco_kernel::{
    ConfigurationSource, FirstStart, NodeRegistered, PluginChange, Registered, RegisteredIntent,
    RegistrationRequest, Registry, RegistryDeps, RegistryError, Store, StoreError,
};
use std::{collections::BTreeMap, sync::Arc};
use tokio_util::sync::CancellationToken;

impl Development {
    /// Restore accepted behavior, then register the names this host reserves that no
    /// registration has given code.
    pub async fn open(&self, deps: RegistryDeps) -> Result<Arc<Registry>, Failed> {
        let _operation = self.operation.lock().await;
        self.start(deps)
            .await
            .map_err(|error| Operation::Startup.failed(error))
    }

    async fn start(&self, deps: RegistryDeps) -> Result<Arc<Registry>, DevelopmentError> {
        let cancel = CancellationToken::new();
        let initial_cancel = cancel.clone();
        let registry = Registry::open(
            deps,
            async |first: &mut FirstStart<'_>| {
                let units = self.units().await?;
                let own = first.node_intent();
                let (own, _text_only) =
                    self.node_request(units.node, &own, Initiator::Host).await?;
                if let Some(own) = own {
                    first.admit_node_intent(own)?;
                }
                // Nothing is in effect before the first registration, which brings its
                // `config.toml`.
                let environment = NodeEnvironment {
                    in_effect: Arc::default(),
                    node: first.node_settings()?,
                };
                let baseline = first.baseline()?;
                let unbuilt = self
                    .space_changes(units.space, &baseline, &initial_cancel)
                    .await?;
                let prepared = self
                    .build_changed(unbuilt, &environment, &initial_cancel)
                    .await?;
                self.request(&baseline, prepared, Initiator::Host).await
            },
            DevelopmentError::from,
        )
        .await?;
        // The registration may not come about while this node is whole: the registry rejects
        // it, what this node would then run cannot be put together here, another node's
        // registration came first, or the control plane did not decide it. The names then stay unregistered, the node
        // starts, the status reports them, and the next apply carries them. Any other failure
        // stops startup.
        match self.name_reserved(&registry, &cancel).await {
            Ok(()) => {}
            Err(DevelopmentError::Registry(
                error @ (RegistryError::Rejected(_)
                | RegistryError::FactoryNotShipped(_)
                | RegistryError::Conflict(_)
                | RegistryError::Store(
                    StoreError::ControlPlaneUnavailable(_)
                    | StoreError::LeaderTookNothing { .. }
                    | StoreError::Undecided { .. }
                    | StoreError::ArtifactUnobtained { .. },
                )),
            )) => {
                tracing::warn!(%error, "the names this host reserves were not registered");
            }
            Err(error) => return Err(error),
        }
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
    ) -> Result<(), DevelopmentError> {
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
    ) -> Result<Applied, Failed> {
        let _operation = self.operation.lock().await;
        self.register_home(registry, initiator, cancel)
            .await
            .map_err(|error| Operation::Apply.failed(error))
    }

    async fn register_home(
        &self,
        registry: &Registry,
        initiator: Initiator,
        cancel: &CancellationToken,
    ) -> Result<Applied, DevelopmentError> {
        check_cancelled(cancel)?;
        let units = self.units().await?;
        let (node, mut text_only) = self
            .register_node(registry, units.node, initiator.clone())
            .await?;
        match self
            .register_space(registry, units.space, initiator, cancel)
            .await
        {
            Ok(mut applied) => {
                text_only.append(&mut applied.text_only);
                Ok(Applied {
                    node,
                    text_only,
                    ..applied
                })
            }
            Err(source) => Err(match node {
                Some(node) => DevelopmentError::NodeStands {
                    node: Box::new(node),
                    source: Box::new(source),
                },
                None => source,
            }),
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
    ) -> Result<(Option<NodeRegistered>, Vec<IntentPath>), DevelopmentError> {
        let baseline = registry.node_intent(None).await?;
        let (request, text_only) = self.node_request(units, &baseline, initiator).await?;
        let registered = match request {
            Some(request) => Some(registry.register_node_intent(request).await?),
            None => None,
        };
        Ok((registered, text_only))
    }

    /// Build and register the Space's intent as `units` hold it, when it differs from what is
    /// registered.
    ///
    /// A registration takes this node through the latest registration by itself. With nothing
    /// to register, the node tries to move there all the same: when it stays behind, what
    /// keeps it may have changed outside the home.
    ///
    /// The builds get the variables in effect now, which hold what the node registered for
    /// itself in this apply.
    async fn register_space(
        &self,
        registry: &Registry,
        units: SpaceUnits,
        initiator: Initiator,
        cancel: &CancellationToken,
    ) -> Result<Applied, DevelopmentError> {
        let baseline = registry.registered_intent(None).await?;
        let unbuilt = self.space_changes(units, &baseline, cancel).await?;
        // The builds get what is in effect on this node now, which a node that stays behind
        // the baseline keeps.
        let environment = NodeEnvironment::of(&registry.view());
        let mut prepared = self.build_changed(unbuilt, &environment, cancel).await?;
        check_cancelled(cancel)?;
        let builds = std::mem::take(&mut prepared.builds);
        let text_only = std::mem::take(&mut prepared.text_only);
        let (registered, unfollowed) = if prepared.changed() {
            let request = self.request(&baseline, prepared, initiator).await?;
            (Some(self.register(registry, request, cancel).await?), None)
        } else {
            // What kept a node that stays behind may have changed outside the home.
            match registry.catch_up(cancel).await {
                Ok(()) => (None, None),
                Err(stopped @ RegistryError::Stopped) => return Err(stopped.into()),
                Err(reason) => (None, Some(reason)),
            }
        };
        Ok(Applied {
            node: None,
            registered,
            unfollowed,
            builds,
            text_only,
        })
    }

    pub(super) async fn register(
        &self,
        registry: &Registry,
        request: RegistrationRequest,
        cancel: &CancellationToken,
    ) -> Result<Registered, DevelopmentError> {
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
    ) -> Result<RegistrationRequest, DevelopmentError> {
        let configuration = match prepared.configuration {
            Some(configuration) => Some(ConfigurationSource {
                document: configuration.document,
                source: self.store.put_blob(&configuration.bytes).await?,
            }),
            None => None,
        };
        let mut plugins = std::collections::BTreeMap::new();
        for (name, change) in prepared.plugins {
            let change = match change {
                Change::Code {
                    artifact,
                    sdk,
                    tree,
                } => PluginChange::Code {
                    source: tree.store(self.store.as_ref()).await?,
                    sdk,
                    artifact,
                },
                Change::Factory => PluginChange::Factory,
                Change::Remove => PluginChange::Remove,
                Change::Rename(to) => PluginChange::Rename(to),
            };
            plugins.insert(name, change);
        }
        Ok(RegistrationRequest {
            initiator,
            base: baseline.registration(),
            configuration,
            plugins,
            instructions: prepared.instructions,
        })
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
