//! A rename moves the source directory and registers the new name as one operation.
use super::{
    Development, DevelopmentError, Failed, Operation, check_cancelled,
    error::io,
    intent::{Change, Prepared},
};
use enco_core::{Initiator, IntentPath, PluginName};
use enco_kernel::{FetchWait, Registered, RegisteredSource, Registry};
use tokio_util::sync::CancellationToken;

impl Development {
    /// Move `plugins/<name>` to `plugins/<to>` and register the new name in one operation.
    pub async fn rename(
        &self,
        registry: &Registry,
        name: &PluginName,
        to: &PluginName,
        initiator: Initiator,
        cancel: &CancellationToken,
    ) -> Result<Registered, Failed> {
        let _operation = self.operation.lock().await;
        let operation = Operation::Rename {
            name: name.clone(),
            to: to.clone(),
        };
        self.move_and_register(registry, name, to, initiator, cancel)
            .await
            .map_err(|error| operation.failed(error))
    }

    async fn move_and_register(
        &self,
        registry: &Registry,
        name: &PluginName,
        to: &PluginName,
        initiator: Initiator,
        cancel: &CancellationToken,
    ) -> Result<Registered, DevelopmentError> {
        check_cancelled(cancel)?;
        self.follow_home(registry, FetchWait::Never, cancel).await?;
        registry.check_rename(name, to).await?;
        let source = IntentPath::Plugin(name.clone()).locate(&self.home);
        let destination = IntentPath::Plugin(to.clone()).locate(&self.home);
        // Do not follow links: a dangling symlink still occupies the target path.
        match tokio::fs::symlink_metadata(&destination).await {
            Ok(_) => return Err(DevelopmentError::DirectoryExists { name: to.clone() }),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(io(&destination, &error).into()),
        }
        let baseline = registry.registered_intent(None).await?;
        if !baseline
            .plugins
            .get(name)
            .and_then(|plugin| plugin.code.as_ref())
            .is_some_and(|code| matches!(code, RegisteredSource::Directory { .. }))
        {
            return Err(DevelopmentError::NoSource { name: name.clone() });
        }
        tokio::fs::rename(&source, &destination)
            .await
            .map_err(|error| io(&source, &error))?;
        let prepared = Prepared {
            plugins: [(name.clone(), Change::Rename(to.clone()))].into(),
            ..Prepared::default()
        };
        let registered = async {
            let request = self.request(&baseline, prepared, initiator).await?;
            self.register(registry, request, cancel).await
        }
        .await
        .map_err(|error| DevelopmentError::Moved(Box::new(error)))?;
        // The directory moved with what the home holds of it, so its baseline moves with it. The
        // registration stands either way; a baseline not moved here is recorded by the next pass
        // of home following.
        let moved = self.store.rename_home_baseline(name.clone(), to.clone());
        if let Err(error) = moved.await {
            tracing::error!(%error, "the baseline of the renamed directory was not moved");
        }
        Ok(registered)
    }
}
