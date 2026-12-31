//! A full node: everything that runs Sessions, composed on top of what runs on every member.
use crate::{application::Base, paths::Paths};
use anyhow::{Context, Result};
use enco_host::{
    BackgroundCommands, Following, FullNodeStore, LIFELINE, Memories, MemoryContextSource,
    SystemClock,
    channel::{ChannelDeps, ChannelSupervisor},
    development::{Development, FactorySources, Manual},
    development_tool_specs, development_tools,
    membership::Membership,
    memory_tool_specs, memory_tools, native_tool_specs, native_tools,
    secrets::Vault,
    self_status_spec, stand_in,
    status::{NodeOverview, StatusTool, give_reports},
};
use enco_kernel::{FactoryPlugin, Kernel, KernelDeps, Registry, RegistryDeps, Store};
use enco_wasm::{WasmRuntime, plugin_limits};
use std::sync::Arc;

include!(concat!(env!("OUT_DIR"), "/sdk.rs"));

include!(concat!(env!("OUT_DIR"), "/embedded_factory.rs"));

include!(concat!(env!("OUT_DIR"), "/manual.rs"));

include!(concat!(env!("OUT_DIR"), "/factory_sources.rs"));

pub(crate) struct FullNode {
    pub base: Base,
    /// Says where a Session is that another node holds, to whoever sends it something.
    pub overview: NodeOverview,
    pub store: Arc<FullNodeStore>,
    pub vault: Arc<Vault>,
    /// Keeps the open secrets in step with what the store applies.
    pub vault_following: Following,
    /// Issues this node's tickets and submits the commands that change the Space's members.
    pub membership: Arc<Membership>,
    /// Hands the nodes that ask to join over the link to `membership`.
    pub membership_following: Following,
    /// Keeps the commands running that calls wait for no longer.
    pub background: Arc<BackgroundCommands>,
    pub kernel: Arc<Kernel>,
    /// Answers what the other nodes ask this one about Sessions, and runs the calls they send.
    pub answering: Following,
    /// Gives the other members this node's report.
    pub reporting: Following,
    pub memories: Arc<Memories>,
    pub development: Arc<Development>,
    /// Keeps unedited Space units in the home in step with accepted registrations.
    pub home_following: Following,
    pub channels: Arc<ChannelSupervisor>,
    pub manual: Following,
}

impl FullNode {
    /// Stop the application's owners in the order that leaves no writer behind, waiting for
    /// `connections` together with the kernel; the store, which every writer writes through,
    /// closes last.
    pub(crate) async fn shutdown(&self, connections: impl Future<Output = ()>) -> Result<()> {
        let channel_result = self.channels.shutdown().await;
        let manual_result = self.manual.shutdown().await;
        let home_result = self.home_following.shutdown().await;
        let (kernel_result, ()) = tokio::join!(self.kernel.shutdown(), connections);
        let (answering_result, reporting_result) =
            tokio::join!(self.answering.shutdown(), self.reporting.shutdown());
        // No call, of a Session here or elsewhere, leaves a command running here any more.
        let background_result = self.background.shutdown().await;
        let registry_result = self.kernel.registry().shutdown().await;
        let vault_result = self.vault_following.shutdown().await;
        let membership_result = self.membership_following.shutdown().await;
        let link_result = self.base.link.close().await;
        // Every writer has stopped, so the store's replica stops last.
        let store_result = self.store.close().await;
        channel_result?;
        manual_result?;
        home_result?;
        kernel_result?;
        answering_result?;
        reporting_result?;
        background_result?;
        registry_result?;
        vault_result?;
        membership_result?;
        link_result?;
        store_result?;
        Ok(())
    }
}

/// Compose the full node of the home at `paths` on top of `base`.
pub(crate) async fn compose(base: Base, paths: &Paths) -> Result<FullNode> {
    tokio::fs::create_dir_all(paths.workspace()).await?;
    let store = Arc::new(FullNodeStore::over(base.space.clone(), paths.workspace()).await?);
    let key_file = paths.secrets_key();
    let vault = Vault::open(store.clone(), &key_file)
        .await
        .with_context(|| format!("open the secrets store with {}", key_file.display()))?;
    let vault = Arc::new(vault);
    let vault_following = vault.clone().follow();
    let clock = Arc::new(SystemClock);
    let membership = Arc::new(Membership::new(
        store.clone(),
        vault.clone(),
        base.link.clone(),
        clock.clone(),
    ));
    let membership_following = membership.clone().follow();
    let program = std::env::current_exe().context("find the program of this process")?;
    stand_in::place(&paths.home, &program)
        .await
        .context("put the `rm` for the commands of `shell_exec` in the home")?;
    let background = BackgroundCommands::start(store.clone(), paths.home.clone(), clock.clone());
    let node = store.node().id;
    let mut tools = native_tools(node, paths.home.clone(), vault.clone(), background.clone())?;
    let (development, registry) =
        open_development(paths, store.clone(), vault.clone(), clock.clone()).await?;
    let home_following = development.clone().follow(registry.clone());
    // Follow before the first write, so no view published in between is missed.
    let manual = development.manual().clone().follow(registry.clone());
    development.manual().write(&registry).await?;
    let memories = Memories::open(
        store.clone(),
        registry.clone(),
        clock.clone(),
        paths.memory_index(),
    )
    .await?;
    tools.extend(memory_tools(memories.clone())?);
    tools.extend(development_tools(development.clone(), registry.clone())?);
    let (status, status_binder) = StatusTool::new(
        base.host.clone(),
        development.clone(),
        store.clone(),
        background.clone(),
    );
    tools.push(status);
    let deps = KernelDeps {
        store: store.clone(),
        registry,
        home: paths.home.clone(),
        machine: base.host.machine.clone(),
        memories: Arc::new(MemoryContextSource::new(memories.clone())),
        tools,
        remote_nodes: store.clone(),
        clock: clock.clone(),
    };
    let kernel = Arc::new(Kernel::start(deps).await?);
    let overview = NodeOverview::new(
        base.host.build.clone(),
        kernel.clone(),
        store.clone(),
        background.clone(),
    );
    let channel_deps = ChannelDeps {
        kernel: kernel.clone(),
        store: store.clone(),
        clock,
        node_overview: overview.clone(),
    };
    let channels = Arc::new(ChannelSupervisor::start(channel_deps, vault.as_ref()));
    status_binder.bind(&kernel, &channels);
    // The calls of other nodes run on this node's tools, which are all ready now.
    let answering = enco_host::answer_questions(kernel.clone(), &store);
    let reporting = give_reports(
        base.space.clone(),
        Some(kernel.registry().clone()),
        base.host.machine.clone(),
    );
    Ok(FullNode {
        base,
        channels,
        overview,
        store,
        vault,
        vault_following,
        membership,
        membership_following,
        background,
        kernel,
        answering,
        reporting,
        memories,
        development,
        home_following,
        manual,
    })
}

/// Build the owner of the development of the home at `paths`, which gets this host's SDK files
/// first, and have it open the registry with what this host ships.
async fn open_development(
    paths: &Paths,
    store: Arc<FullNodeStore>,
    vault: Arc<Vault>,
    clock: Arc<SystemClock>,
) -> Result<(Arc<Development>, Arc<Registry>)> {
    let runtime = Arc::new(WasmRuntime::new(vault.clone())?);
    let sdk = sdk()?;
    sdk.write(&paths.home).await?;
    let manual = Manual::new(&paths.home, MANUAL_FILES, plugin_limits(), store.clone())?;
    let development = Development::new(
        paths.home.clone(),
        sdk,
        FactorySources::new(FACTORY_SOURCES)?,
        manual,
        store.clone(),
        runtime.clone(),
        vault.clone(),
    );
    let registry = development
        .open(RegistryDeps {
            host_tool_names: host_tool_names()?,
            lifeline: LIFELINE.map(String::from).into(),
            store,
            runtime,
            secrets: vault,
            factory: factory()?,
            composer: FACTORY_COMPOSER.parse()?,
            owners: enco_host::TABLE_OWNERS.into(),
            clock,
        })
        .await?;
    Ok((development, registry))
}

/// The plugins shipped in this binary.
fn factory() -> Result<Vec<FactoryPlugin>> {
    FACTORY
        .iter()
        .map(|&(name, id, artifact)| {
            Ok(FactoryPlugin {
                name: name.parse()?,
                id: id.parse()?,
                artifact,
            })
        })
        .collect()
}

/// Every tool name the host provides, which plugins may not take.
fn host_tool_names() -> Result<Vec<String>> {
    Ok(native_tool_specs()?
        .into_iter()
        .chain(memory_tool_specs()?)
        .chain(development_tool_specs()?)
        .chain([self_status_spec()])
        .chain(enco_kernel::builtin_tool_specs()?)
        .map(|spec| spec.name)
        .collect())
}
