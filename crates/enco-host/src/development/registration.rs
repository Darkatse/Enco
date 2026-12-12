//! Every management entry prepares content here, then offers it to the registry as one
//! registration.
use super::{
    Applied, Development, DevelopmentError, Failed, Operation, check_cancelled,
    intent::{Change, Prepared},
};
use enco_core::{Initiator, PluginName};
use enco_kernel::{
    ConfigurationSource, PluginChange, Registered, RegisteredIntent, RegistrationRequest, Registry,
    RegistryDeps, RegistryError, Store,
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
            |baseline| async move {
                // Nothing runs before the first registration, which brings its `config.toml`.
                let prepared = self
                    .prepare(&baseline, &Arc::default(), &initial_cancel)
                    .await?;
                self.request(&baseline, prepared, Initiator::Host).await
            },
            DevelopmentError::from,
        )
        .await?;
        // The registry may reject the registration, and a node that has not caught up cannot
        // prepare one. Either way the names stay unregistered, the node starts, and the next
        // apply carries them. Any other failure stops startup.
        match self.name_reserved(&registry, &cancel).await {
            Ok(()) => {}
            Err(DevelopmentError::Registry(
                error @ (RegistryError::Rejected(_) | RegistryError::FactoryNotShipped(_)),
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
    /// the registry. Whether a name waits is read as far as this node has followed, so a node
    /// with none to register does not have to catch up first.
    async fn name_reserved(
        &self,
        registry: &Registry,
        cancel: &CancellationToken,
    ) -> Result<(), DevelopmentError> {
        if unregistered(&registry.registered_intent(None).await?).is_empty() {
            return Ok(());
        }
        let baseline = registry.baseline().await?;
        let prepared = Prepared {
            plugins: unregistered(&baseline),
            ..Prepared::default()
        };
        // A registration followed just now may have named them.
        if !prepared.changed() {
            return Ok(());
        }
        let request = self.request(&baseline, prepared, Initiator::Host).await?;
        self.register(registry, request, cancel).await.map(drop)
    }

    /// Capture source, configuration and standing instructions once, then offer the complete
    /// change to the registry.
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
        let baseline = registry.baseline().await?;
        // Read once the node has followed every registration the baseline holds.
        let running = registry.view().config.kernel.environment.clone();
        let mut prepared = self.prepare(&baseline, &running, cancel).await?;
        check_cancelled(cancel)?;
        let builds = std::mem::take(&mut prepared.builds);
        let text_only = std::mem::take(&mut prepared.text_only);
        let registered = if prepared.changed() {
            let request = self.request(&baseline, prepared, initiator).await?;
            Some(self.register(registry, request, cancel).await?)
        } else {
            None
        };
        Ok(Applied {
            registered,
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
                Change::Code { artifact, tree } => PluginChange::Code {
                    source: tree.store(self.store.as_ref()).await?,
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
