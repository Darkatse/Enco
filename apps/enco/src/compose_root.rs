use crate::paths::Paths;
use anyhow::{Context, Result};
use enco_host::{
    Following, LIFELINE, Memories, MemoryContextSource, Opened, SqliteStore, SystemClock,
    development::{Development, FactorySources, Manual},
    development_tool_specs, development_tools,
    membership::Membership,
    memory_tool_specs, memory_tools, native_tools,
    secrets::Vault,
    self_status_spec,
    status::{HostBuild, NodeOverview, StatusTool},
};
use enco_kernel::{FactoryPlugin, Kernel, KernelDeps, RegistryDeps, Store, Tool};
use enco_link::{IrohLink, Keys};
use enco_space::SPACE_VERSION;
use enco_wasm::{WasmRuntime, plugin_limits};
use std::sync::Arc;

include!(concat!(env!("OUT_DIR"), "/sdk.rs"));

include!(concat!(env!("OUT_DIR"), "/embedded_factory.rs"));

include!(concat!(env!("OUT_DIR"), "/manual.rs"));

include!(concat!(env!("OUT_DIR"), "/factory_sources.rs"));

pub(crate) struct Application {
    pub build: HostBuild,
    /// Says where a Session is that another node holds, to whoever sends it something.
    pub overview: NodeOverview,
    pub store: Arc<SqliteStore>,
    pub link: Arc<IrohLink>,
    pub vault: Arc<Vault>,
    /// Keeps the open secrets in step with what the store applies.
    pub vault_following: Following,
    /// Issues this node's tickets and submits the commands that change the Space's members.
    pub membership: Arc<Membership>,
    /// Hands the nodes that ask to join over the link to `membership`.
    pub membership_following: Following,
    pub kernel: Arc<Kernel>,
    /// Answers what the other nodes ask this one, and runs the calls they send.
    pub answering: Following,
    pub memories: Arc<Memories>,
    pub development: Arc<Development>,
    /// Keeps unedited Space units in the home in step with accepted registrations.
    pub home_following: Following,
    pub channels: Arc<enco_host::channel::ChannelSupervisor>,
    pub manual: Following,
    pub paths: Paths,
}

impl Application {
    /// Stop the application's owners in the order that leaves no writer behind, waiting for
    /// `connections` together with the kernel; the store, which every writer writes through,
    /// closes last.
    pub(crate) async fn shutdown(&self, connections: impl Future<Output = ()>) -> Result<()> {
        let channel_result = self.channels.shutdown().await;
        let manual_result = self.manual.shutdown().await;
        let home_result = self.home_following.shutdown().await;
        let (kernel_result, ()) = tokio::join!(self.kernel.shutdown(), connections);
        let answering_result = self.answering.shutdown().await;
        let registry_result = self.kernel.registry().shutdown().await;
        let vault_result = self.vault_following.shutdown().await;
        let membership_result = self.membership_following.shutdown().await;
        let link_result = self.link.close().await;
        // Every writer has stopped, so the store's replica stops last.
        let store_result = self.store.close().await;
        channel_result?;
        manual_result?;
        home_result?;
        kernel_result?;
        answering_result?;
        registry_result?;
        vault_result?;
        membership_result?;
        link_result?;
        store_result?;
        Ok(())
    }
}

pub(crate) async fn compose(paths: &Paths) -> Result<Arc<Application>> {
    tokio::fs::create_dir_all(paths.workspace()).await?;
    let (link, store) = served(paths).await?;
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
        link.clone(),
        clock.clone(),
    ));
    let membership_following = membership.clone().follow();
    let mut tools = native_tools(store.node().id, paths.home.clone(), vault.clone())?;
    let runtime = Arc::new(WasmRuntime::new(vault.clone())?);
    let development =
        open_development(paths, store.clone(), runtime.clone(), vault.clone()).await?;
    let registry = development
        .open(RegistryDeps {
            host_tool_names: host_tool_names(&tools)?,
            lifeline: LIFELINE.iter().map(|s| s.to_string()).collect(),
            store: store.clone(),
            runtime,
            secrets: vault.clone(),
            factory: factory()?,
            composer: FACTORY_COMPOSER.parse()?,
            owners: enco_host::TABLE_OWNERS.into(),
            clock: clock.clone(),
        })
        .await?;
    let machine = enco_host::this_machine().await;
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
    let build = HostBuild {
        version: env!("CARGO_PKG_VERSION").into(),
        revision: env!("ENCO_REVISION").into(),
    };
    let (status, status_binder) = StatusTool::new(
        build.clone(),
        paths.home.to_path_buf(),
        development.clone(),
        store.clone(),
    );
    tools.push(status);
    let deps = KernelDeps {
        store: store.clone(),
        registry,
        home: paths.home.clone(),
        machine: machine.clone(),
        memories: Arc::new(MemoryContextSource::new(memories.clone())),
        tools,
        remote_tools: store.clone(),
        clock: clock.clone(),
    };
    let kernel = Arc::new(Kernel::start(deps).await?);
    let overview = NodeOverview::new(build.clone(), store.clone());
    let channels = Arc::new(enco_host::channel::ChannelSupervisor::start(
        kernel.clone(),
        store.clone(),
        vault.as_ref(),
        clock,
        overview.clone(),
    ));
    status_binder.bind(&kernel, &channels);
    // The calls of other nodes run on this node's tools, which are all ready now.
    let answering = enco_host::answer_questions(kernel.clone(), store.clone(), machine);
    let application = Arc::new(Application {
        channels,
        build,
        overview,
        store,
        link,
        vault,
        vault_following,
        membership,
        membership_following,
        kernel,
        answering,
        memories,
        development,
        home_following,
        manual,
        paths: paths.clone(),
    });
    Ok(application)
}

/// Build the home's development owner after writing this host's SDK files into `paths.home`.
async fn open_development(
    paths: &Paths,
    store: Arc<SqliteStore>,
    runtime: Arc<WasmRuntime>,
    vault: Arc<Vault>,
) -> Result<Arc<Development>> {
    let sdk = sdk()?;
    sdk.write(&paths.home).await?;
    let manual = Manual::new(&paths.home, MANUAL_FILES, plugin_limits(), store.clone())?;
    Ok(Development::new(
        paths.home.clone(),
        sdk,
        FactorySources::new(FACTORY_SOURCES)?,
        manual,
        store,
        runtime,
        vault,
    ))
}

/// Open this node's store and serve it over the node's link to the other members.
///
/// The link is bound from the members' records alone, and the replica then runs over it.
async fn served(paths: &Paths) -> Result<(Arc<IrohLink>, Arc<SqliteStore>)> {
    let opened = SqliteStore::open(paths.store())
        .await
        .map_err(|error| crate::home::guided(error.into()))?;
    let link = Arc::new(link(paths, &opened).await?);
    let store = opened.serve(link.clone(), paths.workspace()).await?;
    Ok((link, Arc::new(store)))
}

/// This node's link to the other members of its Space, as the store lists them and goes on
/// applying them.
async fn link(paths: &Paths, store: &Opened) -> Result<IrohLink> {
    let keys = Keys::open(&paths.link_keys(), store.member())
        .context("open this node's keys for its link to the Space's other members")?;
    IrohLink::bind(keys, SPACE_VERSION, store.nodes())
        .await
        .context("bind this node's link to the Space's other members")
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
fn host_tool_names(tools: &[Arc<dyn Tool>]) -> Result<Vec<String>> {
    Ok(tools
        .iter()
        .map(|tool| tool.spec())
        .chain(memory_tool_specs()?)
        .chain(development_tool_specs()?)
        .chain([self_status_spec()])
        .chain(enco_kernel::builtin_tool_specs()?)
        .map(|spec| spec.name)
        .collect())
}
