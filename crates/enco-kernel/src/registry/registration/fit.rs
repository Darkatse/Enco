//! Whether code runs with its settings on this host: the one check of a pair of bytes and
//! settings, made where the pair first exists on this node.
//!
//! A registration brings settings to bytes, aligning brings a registration's settings to this
//! host's factory code, and a host brings its factory code, which runs with empty settings
//! from the moment the host starts. Recovery and safe mode make no such check: they reach only
//! pairs that passed it.
use super::*;
use std::borrow::Cow;

/// Embedded bytes when this host ships them, otherwise fetched by address from this store or
/// another member.
///
/// A member this node does not reach is waited for: a node asks for what it is to run as soon
/// as it starts, before its links are held.
pub(in crate::registry) async fn artifact(
    deps: &RegistryDeps,
    hash: &ContentHash,
) -> Result<Cow<'static, [u8]>, FetchError> {
    match deps
        .factory
        .iter()
        .find(|factory| ContentHash::of(factory.artifact) == *hash)
    {
        Some(factory) => Ok(Cow::Borrowed(factory.artifact)),
        None => Ok(Cow::Owned(
            deps.store
                .fetch_artifact(hash, FetchWait::ForUnreached)
                .await?,
        )),
    }
}

/// Why code cannot run with its settings on this host.
#[derive(Debug, Clone)]
pub(in crate::registry) enum Unfit {
    /// It did not load, or its settings do not fit the credentials it declares.
    Load(LoadError),
    /// Loaded, it failed its local self-check.
    Probe(Failure),
}

impl Unfit {
    /// The cause that rejects a registration proposing it as `candidate` of `plugin`.
    pub fn cause(self, plugin: &PluginName, candidate: Proposed) -> Cause {
        let plugin = plugin.clone();
        match self {
            Self::Load(error) => Cause::Load {
                plugin,
                candidate,
                error,
            },
            Self::Probe(failure) => Cause::Probe {
                plugin,
                candidate,
                failure,
            },
        }
    }

    /// The fault recorded against code this node was to run.
    pub fn failure(self) -> Failure {
        match self {
            Self::Load(error) => activation::load_failure(error.to_string()),
            Self::Probe(failure) => failure,
        }
    }
}

/// Load `bytes` with `settings`, check that the settings fit the credentials the code declares,
/// and run its self-check.
pub(in crate::registry) async fn fit(
    runtime: &dyn Runtime,
    bytes: &[u8],
    settings: &PluginSettings,
) -> Result<Loaded, Unfit> {
    let loaded = runtime.load(bytes, settings).await.map_err(Unfit::Load)?;
    secrets_fit(&loaded.credentials, settings).map_err(Unfit::Load)?;
    loaded.lifecycle.probe().await.map_err(Unfit::Probe)?;
    Ok(loaded)
}

/// Whether the owner's secret mapping fits the credentials the code declares.
///
/// Every mapped name must have only fixed-origin placements, and every required credential
/// with only fixed-origin placements must be mapped. The rule joins code and settings, so it is
/// checked here, where both are accepted together; a build loads code alone, with no settings
/// to check.
fn secrets_fit(declared: &[Credential], settings: &PluginSettings) -> Result<(), LoadError> {
    let fixed = |name: &String| {
        declared
            .iter()
            .any(|credential| credential.name == *name && !credential.caller_selected())
    };
    if let Some(name) = settings.secrets.keys().find(|name| !fixed(name)) {
        return Err(LoadError::Settings(format!(
            "secret {name} has no declared plugin-owned origin"
        )));
    }
    if let Some(credential) = declared.iter().find(|credential| {
        !credential.caller_selected()
            && credential.required
            && !settings.secrets.contains_key(&credential.name)
    }) {
        return Err(LoadError::Settings(format!(
            "required credential {} has no secret mapping",
            credential.name
        )));
    }
    Ok(())
}
