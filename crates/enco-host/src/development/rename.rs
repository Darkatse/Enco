//! A rename registers a plugin's new name together with everything that names the plugin, and
//! nothing else; the home follows the registration.
//!
//! What names a plugin is its directory, which goes by the registered name, and `config.toml`.
use super::{
    CommonError, ContentFailure, Development, Failed, check_cancelled,
    home::parse_configuration,
    intent::{Change, ConfigurationInput, Prepared},
    registration::registration_by,
    stored::StoredError,
};
use enco_core::{CallId, Initiator, IntentPath, PluginName, RegistrationId, code};
use enco_kernel::{
    FetchWait, Registered, RegisteredIntent, RegistrationRequest, Registry, RegistryError,
};
use tokio_util::sync::CancellationToken;

/// Why renaming a plugin failed.
#[derive(Debug)]
pub enum RenameFailure {
    /// The home holds the plugin's directory, and something else at the new name.
    DirectoryExists(PluginName),
    /// The plugin is a factory plugin, whether its directory replaces the factory code or not;
    /// the host fixes its name.
    Factory(PluginName),
    /// The registered `config.toml`, which is to have the new name, could not be read.
    Unavailable(ContentFailure),
    /// What any operation may meet.
    Common(CommonError),
}

impl RenameFailure {
    pub(super) fn code(&self) -> &'static str {
        match self {
            Self::DirectoryExists(_) | Self::Factory(_) => code::TOOL_INVALID_ARGUMENTS,
            Self::Unavailable(_) => code::TOOL_FAILED,
            Self::Common(error) => error.code(),
        }
    }
}

impl<E: Into<CommonError>> From<E> for RenameFailure {
    fn from(error: E) -> Self {
        Self::Common(error.into())
    }
}

impl From<StoredError> for RenameFailure {
    fn from(error: StoredError) -> Self {
        match error {
            StoredError::Content(cause) => Self::Unavailable(cause),
            StoredError::Store(error) => error.into(),
        }
    }
}

impl Development {
    /// Register the new name `to` for the plugin `name`, there and wherever `config.toml` names
    /// it.
    ///
    /// Unregistered changes of the home stay unregistered: the directory takes them along, and
    /// those of `config.toml` get the new name as well. The home changes only once the rename is
    /// registered, so one that is not leaves it as it was.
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
            let latest = registry.registered_intent(None).await?;
            let request = self.rename_request(&latest, name, to, initiator).await?;
            Ok(self.register(registry, request, cancel).await?)
        };
        let registered = register.await.map_err(|cause| failed(name, to, cause))?;
        // The registration stands either way; a home that did not follow it here does so in the
        // next pass.
        let followed = self.follow_home(registry, FetchWait::Never, cancel).await;
        if let Err(error) = followed {
            tracing::warn!(%error, "the home did not follow the rename");
        }
        Ok(registered)
    }

    /// The request that renames the plugin `name` of `latest`, the latest registered intent, to
    /// `to`, with its `config.toml` when that names the plugin.
    async fn rename_request(
        &self,
        latest: &RegisteredIntent,
        name: &PluginName,
        to: &PluginName,
        initiator: Initiator,
    ) -> Result<RegistrationRequest, RenameFailure> {
        let plugin = latest.plugins.get(name);
        let plugin = plugin.ok_or_else(|| RegistryError::UnknownPlugin(name.clone()))?;
        if plugin.factory.is_some() || plugin.directory().is_none() {
            return Err(RenameFailure::Factory(name.clone()));
        }
        // Without a directory of the old name, the one of the new name is the plugin's: it was
        // moved ahead of the rename.
        if !self.vacant(name).await? && !self.vacant(to).await? {
            return Err(RenameFailure::DirectoryExists(to.clone()));
        }
        let renames = [(name.clone(), to.clone())].into();
        let configuration = match self.renamed_original(latest, &renames).await? {
            Some(bytes) => {
                let path = IntentPath::Configuration.locate(&self.home);
                let content = parse_configuration(&path, &bytes)?;
                Some(ConfigurationInput { bytes, content })
            }
            None => None,
        };
        let prepared = Prepared {
            configuration,
            plugins: [(name.clone(), Change::Rename(to.clone()))].into(),
            ..Prepared::default()
        };
        Ok(self.request(latest, prepared, initiator).await?)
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
