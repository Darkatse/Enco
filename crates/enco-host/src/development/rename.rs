//! A rename registers the new name, and the plugin's directory follows the registration.
use super::{
    CommonError, Development, Failed, check_cancelled,
    intent::{Change, Prepared},
    registration::registration_by,
};
use enco_core::{CallId, Initiator, PluginName, RegistrationId, code};
use enco_kernel::{FetchWait, Registered, Registry, RegistryError};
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
    /// Register the new name `to` for the plugin `name`, and move its directory there.
    ///
    /// The directory moves as the home follows the registration, with its unregistered changes,
    /// so a rename that is not registered leaves the home as it was.
    pub async fn rename(
        &self,
        registry: &Registry,
        name: &PluginName,
        to: &PluginName,
        initiator: Initiator,
        cancel: &CancellationToken,
    ) -> Result<Registered, Box<Failed>> {
        let _operation = self.operation.lock().await;
        let register = async {
            check_cancelled(cancel)?;
            self.follow_home(registry, FetchWait::Never, cancel).await?;
            let baseline = registry.registered_intent(None).await?;
            let plugin = baseline.plugins.get(name);
            let plugin = plugin.ok_or_else(|| RegistryError::UnknownPlugin(name.clone()))?;
            if plugin.directory().is_none() {
                return Err(RenameFailure::NoSource(name.clone()));
            }
            if !self.vacant(to).await? {
                return Err(RenameFailure::DirectoryExists(to.clone()));
            }
            let prepared = Prepared {
                plugins: [(name.clone(), Change::Rename(to.clone()))].into(),
                ..Prepared::default()
            };
            let request = self.request(&baseline, prepared, initiator).await?;
            Ok(self.register(registry, request, cancel).await?)
        };
        let registered = register.await;
        let registered = registered.map_err(|cause| failed(name, to, cause))?;
        // The registration stands either way; a home that did not follow it here does so in the
        // next pass.
        let followed = self.follow_home(registry, FetchWait::Never, cancel).await;
        if let Err(error) = followed {
            tracing::warn!(%error, "the home did not follow the rename");
        }
        Ok(registered)
    }

    /// What the rename from `name` to `to` that `call` asked for had registered when Enco stopped
    /// in the middle of it.
    ///
    /// It fails as interrupted when it is not known whether the new name was registered.
    pub async fn interrupted_rename(
        &self,
        registry: &Registry,
        call: CallId,
        name: &PluginName,
        to: &PluginName,
    ) -> Result<RegistrationId, Box<Failed>> {
        let registered = registration_by(registry, call).await;
        registered.map_err(|cause| failed(name, to, cause.into()))
    }
}

fn failed(name: &PluginName, to: &PluginName, cause: RenameFailure) -> Box<Failed> {
    Box::new(Failed::Rename {
        name: name.clone(),
        to: to.clone(),
        cause,
    })
}
