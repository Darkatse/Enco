//! A rename moves the source directory and registers the new name as one operation.
use super::{
    CommonError, Development, Failed, check_cancelled,
    error::io,
    intent::{Change, Prepared},
    until_cancelled,
};
use enco_core::{Initiator, IntentPath, PluginName, code};
use enco_kernel::{FetchWait, Registered, Registry};
use tokio_util::sync::CancellationToken;

/// Why renaming a plugin failed.
#[derive(Debug)]
pub enum RenameFailure {
    /// The directory of the new name already exists.
    DirectoryExists(PluginName),
    /// The plugin has no registered source directory to move, as one that follows factory code.
    NoSource(PluginName),
    /// What any operation may meet.
    Common(CommonError),
}

impl RenameFailure {
    pub(super) fn code(&self) -> &'static str {
        match self {
            Self::DirectoryExists(_) | Self::NoSource(_) => code::TOOL_INVALID_ARGUMENTS,
            Self::Common(error) => error.code(),
        }
    }
}

impl<E: Into<CommonError>> From<E> for RenameFailure {
    fn from(error: E) -> Self {
        Self::Common(error.into())
    }
}

impl Development {
    /// Move `plugins/<name>` to `plugins/<to>` and register the new name in one operation.
    pub async fn rename(
        &self,
        registry: &Registry,
        name: &PluginName,
        to: &PluginName,
        initiator: Initiator,
        cancel: &CancellationToken,
    ) -> Result<Registered, Box<Failed>> {
        let _operation = self.operation.lock().await;
        let mut moved = false;
        let renamed = async {
            check_cancelled(cancel)?;
            self.follow_home(registry, FetchWait::Never, cancel).await?;
            let source = IntentPath::Plugin(name.clone()).locate(&self.home);
            let destination = IntentPath::Plugin(to.clone()).locate(&self.home);
            // Do not follow links: a dangling symlink still occupies the target path.
            match tokio::fs::symlink_metadata(&destination).await {
                Ok(_) => return Err(RenameFailure::DirectoryExists(to.clone())),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(io(&destination, &error).into()),
            }
            let baseline = registry.registered_intent(None).await?;
            let prepared = Prepared {
                plugins: [(name.clone(), Change::Rename(to.clone()))].into(),
                ..Prepared::default()
            };
            let request = self.request(&baseline, prepared, initiator).await?;
            // What would refuse the rename does so before the directory moves.
            until_cancelled(cancel, registry.check(request.clone())).await??;
            let plugin = baseline.plugins.get(name);
            if !plugin.is_some_and(|plugin| plugin.directory().is_some()) {
                return Err(RenameFailure::NoSource(name.clone()));
            }
            tokio::fs::rename(&source, &destination)
                .await
                .map_err(|error| io(&source, &error))?;
            moved = true;
            let registered = self.register(registry, request, cancel).await?;
            // The directory moved with what the home holds of it, so its baseline moves with it.
            // The registration stands either way; a baseline not moved here is recorded by the
            // next pass of home following.
            let baseline = self.store.rename_home_baseline(name.clone(), to.clone());
            if let Err(error) = baseline.await {
                tracing::error!(%error, "the baseline of the renamed directory was not moved");
            }
            Ok(registered)
        };
        let renamed = renamed.await;
        renamed.map_err(|cause| {
            let (name, to) = (name.clone(), to.clone());
            Box::new(Failed::Rename {
                name,
                to,
                moved,
                cause,
            })
        })
    }
}
