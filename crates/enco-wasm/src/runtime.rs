//! Turns component bytes into a loaded plugin.
//!
//! A component may import only WASI and the `enco:plugin` `host` and `types` interfaces of a
//! compatible version; any other import, `completion` included, is rejected at load. Only a tool
//! plugin may import `host`: a component exporting anything else computes from its arguments.
use crate::{
    bindings::{
        BasePre, CONTRACT_VERSION, ChannelPluginPre, CompletionPluginPre, ComposerPluginPre,
        DecisionPluginPre, EmbeddingPluginPre, ToolPluginPre, enco::plugin::host,
    },
    credentials,
    engine::WasmEngine,
    host_imports::HostState,
    plugin::WasmPlugin,
};
use async_trait::async_trait;
use enco_core::{ContentHash, Failure, PluginSettings, code};
use enco_kernel::{
    Channel, Credential, Decision, Embedding, HeaderPlacement, LoadError, Loaded, Location,
    Placement, Provider, Runtime, Secrets,
};
use std::sync::Arc;
use wasmtime::component::{Component, HasSelf, Linker};

/// The host's plugin runtime: one engine and one HTTP client shared by every loaded plugin.
///
/// A loaded plugin keeps no endpoint or credential value: the endpoint comes with each call,
/// and each call values the credentials from the node's secrets as they are then.
pub struct WasmRuntime {
    engine: Arc<WasmEngine>,
    http: reqwest::Client,
    secrets: Arc<dyn Secrets>,
}

/// Why the plugin runtime could not start.
#[derive(Debug, thiserror::Error)]
pub enum WasmError {
    /// Wasmtime could not create the engine or its compiled-code cache.
    #[error("Wasm engine: {0}")]
    Engine(wasmtime::Error),
    /// The engine's epoch clock thread could not start.
    #[error("Wasm epoch clock: {0}")]
    Clock(std::io::Error),
    /// The HTTP client could not be built.
    #[error("HTTP client: {0}")]
    Http(#[from] reqwest::Error),
}

impl WasmRuntime {
    /// Start the shared engine and its epoch clock thread, and build the HTTP client; credentials
    /// are valued from `secrets`.
    pub fn new(secrets: Arc<dyn Secrets>) -> Result<Self, WasmError> {
        Ok(Self {
            engine: Arc::new(WasmEngine::new()?),
            http: reqwest::Client::builder()
                .user_agent(crate::host_imports::USER_AGENT)
                .redirect(same_origin_redirects())
                .build()?,
            secrets,
        })
    }
}

/// The HTTP client's redirect policy: follow redirects only within one origin.
///
/// Credentials attach by origin, while reqwest strips only a few known headers when a redirect
/// changes host. Any redirect that leaves the origin is therefore returned to the plugin as the
/// response.
fn same_origin_redirects() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|attempt| {
        let leaves_origin = attempt
            .previous()
            .last()
            .is_some_and(|previous| previous.origin() != attempt.url().origin());
        if leaves_origin {
            attempt.stop()
        } else if attempt.previous().len() > crate::limits::HTTP_MAX_REDIRECTS {
            attempt.error("too many redirects")
        } else {
            attempt.follow()
        }
    })
}

/// In a 0.x contract the minor version is the compatibility boundary.
fn same_major(version: &str) -> bool {
    version
        .split('.')
        .take(2)
        .eq(CONTRACT_VERSION.split('.').take(2))
}

#[async_trait]
impl Runtime for WasmRuntime {
    async fn load(&self, artifact: &[u8], settings: &PluginSettings) -> Result<Loaded, LoadError> {
        let hash = ContentHash::of(artifact);
        let bytes = artifact.to_vec();
        let engine = self.engine.engine.clone();
        let component = tokio::task::spawn_blocking(move || Component::new(&engine, &bytes))
            .await
            .map_err(load_error)?
            .map_err(load_error)?;
        check_contract(&component, &self.engine.engine)?;
        let mut linker = Linker::new(&self.engine.engine);
        wasmtime_wasi::p2::add_to_linker_async(&mut linker).map_err(load_error)?;
        host::add_to_linker::<_, HasSelf<HostState>>(&mut linker, |s| s).map_err(load_error)?;
        let pre = linker.instantiate_pre(&component).map_err(load_error)?;
        let lifecycle = BasePre::new(pre.clone()).map_err(load_error)?;
        // Wasmtime handles compatible patch versions when resolving an export.
        let exports = |interface: &str| {
            component
                .get_export_index(None, format!("enco:plugin/{interface}@{CONTRACT_VERSION}"))
                .is_some()
        };
        // Every export but `tools` reads only its arguments: the host carries out a mapper's
        // requests and fixes a composition's world, so the component must not reach the host's
        // capabilities itself.
        let pure = ["channel", "completion", "embedding", "decision", "composer"]
            .into_iter()
            .find(|interface| exports(interface));
        if let Some(interface) = pure
            && component
                .component_type()
                .imports(&self.engine.engine)
                .any(|(name, _)| name.starts_with("enco:plugin/host@"))
        {
            return Err(LoadError::Component(format!(
                "a component exporting {interface} computes from its arguments and cannot import host capabilities; only tool plugins can"
            )));
        }
        let completion = exports("completion")
            .then(|| CompletionPluginPre::new(pre.clone()))
            .transpose()
            .map_err(load_error)?;
        let embedding = exports("embedding")
            .then(|| EmbeddingPluginPre::new(pre.clone()))
            .transpose()
            .map_err(load_error)?;
        let decision = exports("decision")
            .then(|| DecisionPluginPre::new(pre.clone()))
            .transpose()
            .map_err(load_error)?;
        let composer = exports("composer")
            .then(|| ComposerPluginPre::new(pre.clone()))
            .transpose()
            .map_err(load_error)?;
        let channel = exports("channel")
            .then(|| ChannelPluginPre::new(pre.clone()))
            .transpose()
            .map_err(load_error)?;
        let tools = exports("tools")
            .then(|| ToolPluginPre::new(pre))
            .transpose()
            .map_err(load_error)?;
        if completion.is_none()
            && embedding.is_none()
            && decision.is_none()
            && tools.is_none()
            && composer.is_none()
            && channel.is_none()
        {
            return Err(LoadError::Component(
                "component exports none of completion, embedding, decision, composer, channel or tools"
                    .into(),
            ));
        }
        let plugin = WasmPlugin {
            lifecycle,
            completion,
            embedding,
            decision,
            engine: self.engine.clone(),
            http: self.http.clone(),
            name: hash.to_string()[..8].into(),
            settings: settings.clone(),
            credentials: Vec::new(),
            channel_origins: Vec::new(),
            secrets: self.secrets.clone(),
        };
        describe(plugin, tools, composer, channel).await
    }
}

/// Evaluate declarations once against the code's accepted configuration.
async fn describe(
    mut plugin: WasmPlugin,
    tools: Option<ToolPluginPre<HostState>>,
    composer: Option<ComposerPluginPre<HostState>>,
    channel: Option<ChannelPluginPre<HostState>>,
) -> Result<Loaded, LoadError> {
    let description = plugin
        .describe(&plugin.settings.config)
        .await
        .map_err(describe_error)?;
    let config_schema = serde_json::from_str(&description.config_schema)
        .map_err(|e| LoadError::Component(format!("configuration schema is not JSON: {e}")))?;
    let declared_credentials = description
        .credentials
        .into_iter()
        .map(credential)
        .collect::<Vec<_>>();
    plugin.credentials = credentials::declarations(&declared_credentials)?;
    let secrets = credentials::fixed(&plugin.credentials, &plugin.settings)
        .map(|(_, secret)| secret.clone())
        .collect();
    let (channel_origins, channel_pacing) = match &channel {
        Some(pre) => plugin
            .invoke(
                crate::call_world::CallWorld::Mapper,
                Default::default(),
                async |mut store| {
                    let instance = pre.instantiate_async(&mut store).await?;
                    let channel = instance.enco_plugin_channel();
                    let origins = channel.call_origins(&mut store).await?;
                    let pacing = channel.call_pacing(&mut store).await?;
                    Ok(Ok((origins, pacing)))
                },
            )
            .await
            .map_err(LoadError::Plugin)?,
        None => (Vec::new(), None),
    };
    plugin.channel_origins = channel_origins
        .iter()
        .map(|origin| {
            crate::origins::Origin::parse(origin)
                .map_err(|error| LoadError::Component(format!("channel origin {origin}: {error}")))
        })
        .collect::<Result<_, _>>()?;
    let channel_pacing = channel_pacing
        .map(crate::channel_convert::pacing)
        .transpose()
        .map_err(LoadError::Component)?;
    let plugin = Arc::new(plugin);
    let tools = match tools {
        Some(pre) => Some(
            crate::tools::load(plugin.clone(), pre)
                .await
                .map_err(LoadError::Plugin)?,
        ),
        None => None,
    };
    let composer = match composer {
        Some(pre) => Some(
            crate::composer::load(plugin.clone(), pre)
                .await
                .map_err(LoadError::Plugin)?,
        ),
        None => None,
    };
    Ok(Loaded {
        summary: description.summary,
        config_schema,
        credentials: declared_credentials,
        channel_origins,
        secrets,
        tools,
        composer,
        channel: channel.map(|pre| {
            Arc::new(crate::channel::WasmChannel::new(
                plugin.clone(),
                pre,
                channel_pacing,
            )) as Arc<dyn Channel>
        }),
        lifecycle: plugin.clone(),
        completion: plugin
            .completion
            .is_some()
            .then(|| plugin.clone() as Arc<dyn Provider>),
        embedding: plugin
            .embedding
            .is_some()
            .then(|| plugin.clone() as Arc<dyn Embedding>),
        decision: plugin
            .decision
            .is_some()
            .then(|| plugin.clone() as Arc<dyn Decision>),
    })
}

fn credential(value: crate::bindings::lifecycle::Credential) -> Credential {
    let crate::bindings::lifecycle::Credential {
        name,
        required,
        placements,
    } = value;
    Credential {
        name,
        required,
        placements: placements
            .into_iter()
            .map(|value| {
                let crate::bindings::lifecycle::Placement { origin, location } = value;
                let location = match location {
                    crate::bindings::lifecycle::Location::Header(value) => {
                        let crate::bindings::lifecycle::HeaderPlacement { name, prefix } = value;
                        Location::Header(HeaderPlacement { name, prefix })
                    }
                    crate::bindings::lifecycle::Location::Path(prefixes) => {
                        Location::Path(prefixes)
                    }
                    crate::bindings::lifecycle::Location::Frame(pointer) => {
                        Location::Frame(pointer)
                    }
                };
                Placement { origin, location }
            })
            .collect(),
    }
}

/// A component that rejects its configuration reports `config.invalid` from `describe`.
fn describe_error(failure: Failure) -> LoadError {
    if failure.code == code::CONFIG_INVALID {
        LoadError::Settings(failure.message)
    } else {
        LoadError::Plugin(failure)
    }
}

fn load_error(error: impl std::fmt::Display) -> LoadError {
    LoadError::Component(error.to_string())
}

fn check_contract(component: &Component, engine: &wasmtime::Engine) -> Result<(), LoadError> {
    for (name, _) in component.component_type().exports(engine) {
        if let Some((_, version)) = name
            .strip_prefix("enco:plugin/")
            .and_then(|name| name.rsplit_once('@'))
        {
            check_version(version)?;
        }
    }
    for (name, _) in component.component_type().imports(engine) {
        if name.starts_with("enco:plugin/completion@") {
            return Err(LoadError::Component("plugins cannot import completion; model calls must be recorded as Attempts by the kernel".into()));
        }
        if let Some(version) = name
            .strip_prefix("enco:plugin/host@")
            .or_else(|| name.strip_prefix("enco:plugin/types@"))
        {
            check_version(version)?;
        } else if !name.starts_with("wasi:") {
            return Err(LoadError::Component(format!(
                "unsupported plugin import {name}; only host interfaces are available"
            )));
        }
    }
    Ok(())
}

fn check_version(version: &str) -> Result<(), LoadError> {
    if same_major(version) {
        Ok(())
    } else {
        Err(LoadError::Component(format!(
            "built against enco:plugin@{version}; this host links enco:plugin@{CONTRACT_VERSION}, rebuild the plugin"
        )))
    }
}
