#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "shared test support fails the test by panicking"
)]
use async_trait::async_trait;
use enco_core::*;
use enco_host::{
    link::{Link, Unlinked},
    *,
};
use enco_kernel::*;
use enco_space::Moment;
use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::sync::Notify;

mod composer;
mod development;
mod mesh;
mod schedules;
pub mod sides;
pub mod space;
pub use composer::*;
pub use development::*;
pub use mesh::{Mesh, MeshLink, Pause};
pub use schedules::*;

/// A control plane out of reach of a node that misses `node` alone, for `why`.
pub fn misses(node: &str, why: Missing) -> Unavailable {
    let node = node.parse().unwrap();
    Unavailable::OutOfReach {
        missing: vec![MissingNode { node, why }],
    }
}

/// Whether `unavailable` says that the control plane has stopped on `node`, and that nothing else
/// is missing.
pub fn has_stopped(node: &str, unavailable: &Unavailable) -> bool {
    let Unavailable::OutOfReach { missing } = unavailable else {
        return false;
    };
    matches!(&missing[..], [missing] if missing.node.as_str() == node
        && matches!(missing.why, Missing::Stopped { .. }))
}

/// A plugin whose admission probe has a fixed result.
pub struct ScriptedLifecycle(pub Result<(), Failure>);

#[async_trait]
impl Lifecycle for ScriptedLifecycle {
    async fn probe(&self) -> Result<(), Failure> {
        self.0.clone()
    }
}

pub struct ScriptedProvider {
    pub embedding_failure: Mutex<Option<Failure>>,
    pub embedding_dimensions: std::sync::atomic::AtomicUsize,
    pub steps: Mutex<VecDeque<Result<Completion, CompleteError>>>,
    pub requests: Mutex<Vec<ProviderRequest>>,
    pub settings: Mutex<Vec<ProviderSettings>>,
}

impl ScriptedProvider {
    pub fn new(steps: Vec<Result<Completion, Failure>>) -> Arc<Self> {
        Self::answering(
            steps
                .into_iter()
                .map(|step| step.map_err(CompleteError::from))
                .collect(),
        )
    }

    /// Append answers to the script.
    pub fn script(&self, steps: impl IntoIterator<Item = Result<Completion, Failure>>) {
        self.steps.lock().unwrap().extend(
            steps
                .into_iter()
                .map(|step| step.map_err(CompleteError::from)),
        );
    }

    /// Scripts answers that may also turn a request away as too large.
    pub fn answering(steps: Vec<Result<Completion, CompleteError>>) -> Arc<Self> {
        Arc::new(Self {
            embedding_failure: Mutex::new(None),
            embedding_dimensions: std::sync::atomic::AtomicUsize::new(64),
            steps: Mutex::new(steps.into()),
            requests: Mutex::new(vec![]),
            settings: Mutex::new(vec![]),
        })
    }
}

#[async_trait]
impl Provider for ScriptedProvider {
    async fn complete(
        &self,
        settings: &ProviderSettings,
        request: ProviderRequest,
        _record: Option<Recording>,
    ) -> Result<Answered, StoreError> {
        self.requests.lock().unwrap().push(request);
        self.settings.lock().unwrap().push(settings.clone());
        let result = self
            .steps
            .lock()
            .unwrap()
            .pop_front()
            .expect("unexpected extra provider request");
        Ok(Answered {
            result,
            origin: None,
        })
    }
}

#[async_trait]
impl Embedding for ScriptedProvider {
    async fn embed(
        &self,
        _settings: &ProviderSettings,
        inputs: Vec<String>,
    ) -> Result<Vec<Vec<f32>>, Failure> {
        if let Some(failure) = self.embedding_failure.lock().unwrap().clone() {
            return Err(failure);
        }
        Ok(vectors(
            &inputs,
            self.embedding_dimensions
                .load(std::sync::atomic::Ordering::SeqCst),
        ))
    }
}

pub const FACTORY_BYTES: &[u8] = b"scripted-factory";
pub const FIXTURE_ID: &str = "01M3X4HYHSE2M3523YK35VX60W";

pub struct ScriptedRuntime {
    exports: Mutex<HashMap<ContentHash, Loaded>>,
}

impl Default for ScriptedRuntime {
    fn default() -> Self {
        Self {
            exports: Mutex::new(
                [(
                    ContentHash::of(COMPOSER_BYTES),
                    composer_loaded(Arc::new(TestComposer)),
                )]
                .into(),
            ),
        }
    }
}

impl ScriptedRuntime {
    pub fn insert(&self, bytes: &[u8], loaded: Loaded) {
        self.exports
            .lock()
            .unwrap()
            .insert(ContentHash::of(bytes), loaded);
    }
}

#[async_trait]
impl Runtime for ScriptedRuntime {
    async fn load(&self, bytes: &[u8], _config: &PluginSettings) -> Result<Loaded, LoadError> {
        self.exports
            .lock()
            .unwrap()
            .get(&ContentHash::of(bytes))
            .cloned()
            .ok_or_else(|| LoadError::Component("unknown fixture artifact".into()))
    }
}

/// A generation as every node runs it when its registration named its bytes.
pub fn named(id: GenerationId) -> GenerationCode {
    GenerationCode { id, factory: None }
}

pub fn running_activation(plugin: &PluginStatus) -> Option<&Activation> {
    plugin.running.activation()
}

/// The code a plugin runs, named with its plugin.
pub fn running_code(plugin: &PluginStatus) -> Option<CodeRef> {
    Some(CodeRef {
        plugin: plugin.id,
        code: running_activation(plugin)?.reference.code(),
    })
}

pub fn store_paths(root: &Path) -> StorePaths {
    StorePaths {
        home: home_at(root),
        db: root.join("enco.db"),
        blobs: root.join("blobs"),
        artifacts: root.join("artifacts"),
    }
}

/// Kill everything `runtime` runs, as a crash does, and wait until all of it is gone: what it
/// held, such as an open store, is then released.
pub async fn crash(runtime: tokio::runtime::Runtime) {
    tokio::task::spawn_blocking(move || runtime.shutdown_timeout(Duration::from_secs(15)))
        .await
        .unwrap();
}

/// Have the database of the store at `root` refuse what `what` names, until the trigger `refuse`
/// is dropped.
pub fn refusing(root: &Path, what: &str) -> rusqlite::Connection {
    let database = rusqlite::Connection::open(root.join("enco.db")).unwrap();
    let trigger =
        format!("CREATE TRIGGER refuse BEFORE {what} BEGIN SELECT RAISE(FAIL, 'refused'); END");
    database.execute_batch(&trigger).unwrap();
    database
}

pub fn allow(database: &rusqlite::Connection) {
    database.execute_batch("DROP TRIGGER refuse").unwrap();
}

/// Have the node of `store` take `account`, anew when it has it already; the hold it is in.
pub async fn hold_account(store: &FullNodeStore, account: &ChannelAccount) -> Epoch {
    let held = store.take_account(account, None).await.unwrap();
    held.unwrap().epoch()
}

/// Close `store` and let go of it: its database can be opened again at once.
pub async fn close(store: impl std::borrow::Borrow<FullNodeStore>) {
    store.borrow().close().await.unwrap();
}

/// Stop a host as its shutdown does: `kernel` settles and ends, then `store` closes.
pub async fn shut_down(kernel: Kernel, store: Arc<FullNodeStore>) {
    kernel.shutdown().await.unwrap();
    drop(kernel);
    close(store).await;
}

/// The name of every fixture store's node.
pub const NODE: &str = "test-node";

/// Where the fixture node at `root` keeps its key for receiving secrets.
pub fn key_file(root: &Path) -> PathBuf {
    root.join("keys/secrets.key")
}

/// Found the Space of the fixture store at `root` with its node named [`NODE`] and its key pair
/// for secrets at [`key_file`], as `enco init` does; a founded Space is left as it is. Returns
/// the node's member record.
///
/// The node declares no address, and its keys for the link are text the host does not read.
pub async fn found(root: &Path) -> Member {
    SpaceStore::found(&store_paths(root), || {
        Ok::<_, enco_host::OpenStoreError>(Entrant {
            name: NODE.parse().unwrap(),
            kind: MemberKind::full(enco_host::secrets::ensure_key_pair(&key_file(root)).unwrap()),
            identity_key: IdentityKey::new(format!("identity key of {NODE}")),
            endpoint: EndpointId::new(format!("endpoint of {NODE}")),
            addresses: Default::default(),
        })
    })
    .await
    .unwrap()
}

/// The store a fixture home uses, founded first; its Sessions start in `workspace/`.
pub async fn open_store(root: &Path) -> FullNodeStore {
    found(root).await;
    serve(root).await.unwrap()
}

/// Open the store of the fixture home at `root`, whose node is its Space's only member, and
/// start its replica.
pub async fn serve(root: &Path) -> Result<FullNodeStore, enco_host::OpenStoreError> {
    let opened = SpaceStore::open(store_paths(root)).await?;
    let space = opened.serve(Arc::new(Unlinked), runtime_clock()).await?;
    Ok(FullNodeStore::over(space, root.join("workspace")).await?)
}

/// The store of the full node that `opened` is of, with its home at `root`, over `link`.
pub async fn full_store(opened: Opened, link: Arc<dyn Link>, root: &Path) -> Arc<FullNodeStore> {
    let space = opened.serve(link, runtime_clock()).await.unwrap();
    let store = FullNodeStore::over(space, root.join("workspace"));
    Arc::new(store.await.unwrap())
}

/// The Sessions this node holds that the kernel lists, each with what its actor is doing.
pub async fn sessions_here(kernel: &Kernel) -> Vec<(SessionRecord, ActorState)> {
    let sessions = kernel.sessions().await.unwrap().into_iter();
    sessions
        .filter_map(|SessionStatus { session, place, .. }| match place {
            Place::Here(actor) => Some((session, actor)),
            Place::Elsewhere(_) => None,
        })
        .collect()
}

/// Wait until the status of `kernel` satisfies `reached`, within a bound.
pub async fn until_status(kernel: &Kernel, reached: impl Fn(&Status) -> bool) {
    let waiting = async {
        while !reached(&kernel.status().await.unwrap()) {
            tokio::task::yield_now().await;
        }
    };
    tokio::time::timeout(Duration::from_secs(10), waiting)
        .await
        .unwrap();
}

/// Whether the actor of `session` has stopped on this node.
pub fn session_stopped(status: &Status, session: SessionId) -> bool {
    status.sessions.iter().any(|known| {
        known.session.id == session
            && matches!(known.place, Place::Here(ActorState::Stopped { .. }))
    })
}

/// What a halt or an archive stopped of a tree this node holds.
pub fn stopped_here(outcome: Place<Halted>) -> Halted {
    match outcome {
        Place::Here(halted) => halted,
        Place::Elsewhere(elsewhere) => panic!("the tree is on {}", elsewhere.holder),
    }
}

/// The owner's halt of the subtree under `top`, as the command line gives it.
pub fn halt_of(top: SessionRef) -> Event {
    Event {
        id: EventId::new(),
        session: top.id,
        source: EventSource::Cli,
        body: EventBody::Halt(Halt {
            root: top,
            by: None,
        }),
        received_at: Utc::now(),
    }
}

/// The records of the Sessions this node holds, in creation order.
pub async fn records_here(store: &FullNodeStore) -> Vec<SessionRecord> {
    let sessions = store.sessions().await.unwrap().into_iter();
    sessions
        .filter(|known| known.elsewhere.is_none())
        .map(|known| known.session)
        .collect()
}

/// The unarchived root named `name`, which the control plane creates with the default profile
/// when there is none.
pub async fn root_named(store: &FullNodeStore, name: &str) -> SessionRecord {
    let root = NewRoot {
        id: SessionId::new(),
        name: name.parse().unwrap(),
        profile: ProfileName::default(),
        created_at: chrono::Utc::now(),
    };
    let given = store.create_root(CommandId::new(), root, IfTaken::Reuse);
    let given = given.await.unwrap();
    store.session(given).await.unwrap().unwrap()
}

/// Memory's table is required in production, so the fixture also configures an embedding.
pub fn configuration() -> serde_json::Value {
    serde_json::json!({
        "owner": {"timezone": "UTC"},
        "endpoint": {
            "reply": {"plugin": "fixture", "base_url": "https://fixture.invalid", "model": "fixture", "window_tokens": 128000, "max_output_tokens": 8192},
            "compaction": {"plugin": "fixture", "base_url": "https://fixture.invalid", "model": "fixture", "window_tokens": 128000, "max_output_tokens": 8192},
            "embed": {"plugin": "fixture", "base_url": "https://fixture.invalid", "model": "fixture", "dimensions": 64}
        },
        "profile": {"default": {"reply": ["reply"], "compaction": ["compaction"]}},
        "memory": {"embedding": "embed"}
    })
}

pub fn fixture_endpoint(plugin: &str) -> Endpoint {
    let mut endpoint = KernelSettings::from_document(&configuration(), &COMPOSER.parse().unwrap())
        .unwrap()
        .profiles["default"]
        .reply
        .iter()
        .next()
        .unwrap()
        .endpoint
        .clone();
    endpoint.plugin = plugin.parse().unwrap();
    endpoint
}

/// Exports of the factory fixture, which serves every configured use.
pub fn fixture(completion: Arc<dyn Provider>, embedding: Arc<dyn Embedding>) -> Loaded {
    Loaded {
        lifecycle: Arc::new(ScriptedLifecycle(Ok(()))),
        summary: "fixture".into(),
        config_schema: serde_json::json!({}),
        credentials: Vec::new(),
        channel_origins: Vec::new(),
        secrets: Default::default(),
        tools: None,
        composer: None,
        completion: Some(completion),
        embedding: Some(embedding),
        decision: None,
        channel: None,
    }
}

/// The clocks of a node, which go on with the time of the test's runtime from when it started.
struct RuntimeClock {
    started: tokio::time::Instant,
    at: DateTime<Utc>,
}

impl SteadyClock for RuntimeClock {
    fn now(&self) -> Moment {
        Moment(self.started.elapsed())
    }
}

impl Clock for RuntimeClock {
    fn now(&self) -> DateTime<Utc> {
        self.at + self.started.elapsed()
    }
}

/// The clock that a node counts by how long it is out of contact, and by which it gives its
/// reminders.
pub fn runtime_clock() -> Arc<impl SteadyClock + Clock> {
    Arc::new(RuntimeClock {
        started: tokio::time::Instant::now(),
        at: Utc::now(),
    })
}

/// Have `registry` try to move to the latest registration; why it stays behind when it does.
pub async fn catch_up(registry: &Registry) -> Result<(), RegistryError> {
    let never = tokio_util::sync::CancellationToken::new();
    registry.catch_up(&never).await
}

pub fn registry_deps(
    store: Arc<FullNodeStore>,
    runtime: Arc<dyn Runtime>,
    factory: &'static [u8],
) -> RegistryDeps {
    RegistryDeps {
        lifeline: LIFELINE.map(String::from).into(),
        host_tool_names: native_tool_specs()
            .unwrap()
            .into_iter()
            .chain([self_status_spec()])
            .chain(builtin_tool_specs().unwrap())
            .map(|spec| spec.name)
            .collect(),
        store,
        runtime,
        secrets: secrets(&[FIXTURE_SECRET]),
        factory: vec![
            FactoryPlugin {
                name: "fixture".parse().unwrap(),
                id: FIXTURE_ID.parse().unwrap(),
                artifact: factory,
            },
            FactoryPlugin {
                name: COMPOSER.parse().unwrap(),
                id: COMPOSER_ID.parse().unwrap(),
                artifact: COMPOSER_BYTES,
            },
        ],
        composer: COMPOSER.parse().unwrap(),
        owners: TABLE_OWNERS.into(),
        clock: Arc::new(SystemClock),
    }
}

/// The one secret the fixture node can open, unless a test gives its registry others.
pub const FIXTURE_SECRET: &str = "FIXTURE_KEY";

/// A secrets store whose open set holds each of `names` at version 1, as [`open_secrets`] gives.
pub fn secrets(names: &[&str]) -> Arc<tokio::sync::watch::Sender<Arc<OpenSecrets>>> {
    let versions: Vec<_> = names.iter().map(|name| (*name, 1)).collect();
    Arc::new(tokio::sync::watch::Sender::new(open_secrets(&versions)))
}

/// The open set holding each named Space secret at its version, with a value that differs
/// between versions.
pub fn open_secrets(versions: &[(&str, u64)]) -> Arc<OpenSecrets> {
    Arc::new(OpenSecrets::from_iter(versions.iter().map(
        |&(name, number)| {
            let secret = OpenSecret {
                value: SecretValue::new(format!("value of {name} at {number}")).unwrap(),
                version: SecretVersion {
                    scope: Scope::Space,
                    number,
                },
            };
            (name.parse().unwrap(), secret)
        },
    )))
}

pub fn factory_runtime(loaded: Loaded) -> Arc<ScriptedRuntime> {
    let runtime = Arc::new(ScriptedRuntime::default());
    runtime.insert(FACTORY_BYTES, loaded);
    runtime
}

pub async fn registry_configured(
    root: &Path,
    loaded: Loaded,
    document: serde_json::Value,
    extra_tools: Vec<ToolSpec>,
) -> (Arc<Registry>, Arc<FullNodeStore>) {
    let store = Arc::new(open_store(root).await);
    let mut deps = registry_deps(store.clone(), factory_runtime(loaded), FACTORY_BYTES);
    deps.host_tool_names
        .extend(extra_tools.into_iter().map(|spec| spec.name));
    let registry = open_registry(deps, configuration_request(&store, document).await)
        .await
        .unwrap();
    (registry, store)
}

pub async fn open_memories(
    root: &Path,
    store: Arc<FullNodeStore>,
    registry: Arc<Registry>,
) -> Arc<Memories> {
    let index = root.join("memory-index");
    Memories::open(store, registry, Arc::new(SystemClock), index)
        .await
        .unwrap()
}

/// The Enco home at `root`.
pub fn home_at(root: &Path) -> Home {
    Home::new(root.to_owned()).unwrap()
}

/// The owner of the background commands of the node of `store`, whose home is at `root`.
pub fn background_commands(store: &Arc<FullNodeStore>, root: &Path) -> Arc<BackgroundCommands> {
    BackgroundCommands::start(store.clone(), home_at(root), Arc::new(SystemClock))
}

/// The machine every fixture node runs on.
pub fn machine() -> Machine {
    Machine {
        system: "Linux".into(),
        architecture: "x86_64".into(),
        cores: 4,
        memory: Some(8 << 30),
    }
}

/// The lifeline is the host's own, so a kernel without its home's registration tools fails to
/// start.
pub async fn kernel_deps(
    root: &Path,
    store: Arc<FullNodeStore>,
    registry: Arc<Registry>,
    memories: Option<Arc<Memories>>,
    development: Option<Arc<enco_host::development::Development>>,
) -> KernelDeps {
    let background = background_commands(&store, root);
    kernel_deps_with(root, store, registry, memories, development, background).await
}

/// As [`kernel_deps`], with `background` as the owner of the commands that go on.
pub async fn kernel_deps_with(
    root: &Path,
    store: Arc<FullNodeStore>,
    registry: Arc<Registry>,
    memories: Option<Arc<Memories>>,
    development: Option<Arc<enco_host::development::Development>>,
    background: Arc<BackgroundCommands>,
) -> KernelDeps {
    let workspace = root.join("workspace");
    std::fs::create_dir_all(&workspace).unwrap();
    let node = store.node().id;
    let secrets = secrets(&[FIXTURE_SECRET]);
    let mut tools = native_tools(node, home_at(root), secrets, background).unwrap();
    let offered: Arc<dyn ContextSource> = match memories {
        Some(memories) => {
            tools.extend(memory_tools(memories.clone()).unwrap());
            Arc::new(MemoryContextSource::new(memories))
        }
        None => Arc::new(NoMemories),
    };
    if let Some(development) = development {
        tools.extend(development_tools(development, registry.clone()).unwrap());
    }
    tools.push(Arc::new(TestStatus(registry.clone())));
    KernelDeps {
        remote_nodes: store.clone(),
        store,
        registry,
        home: home_at(root),
        machine: machine(),
        memories: offered,
        tools,
        clock: Arc::new(SystemClock),
    }
}

/// A kernel without memories still asks for them each Round, and gets none.
struct NoMemories;

#[async_trait::async_trait]
impl ContextSource for NoMemories {
    async fn contribute(&self, _: &ContextQuery) -> Result<OfferedMemories, ContextError> {
        Ok(OfferedMemories::default())
    }
}

pub fn reply(text: &str) -> Result<Completion, Failure> {
    Ok(Completion {
        message: Message::text(Role::Assistant, text),
        usage: Usage {
            input_tokens: 1,
            output_tokens: 1,
            cached_input_tokens: None,
        },
        stop: StopReason::EndTurn,
    })
}

pub fn call(name: &str, args: &str) -> ToolCall {
    ToolCall {
        id: CallId::new(),
        provider_id: format!("provider-{}", CallId::new()),
        name: name.into(),
        arguments: args.into(),
    }
}

pub fn calls(calls: Vec<ToolCall>) -> Result<Completion, Failure> {
    Ok(Completion {
        message: Message {
            role: Role::Assistant,
            parts: calls.into_iter().map(Part::ToolCall).collect(),
        },
        usage: Usage {
            input_tokens: 1,
            output_tokens: 1,
            cached_input_tokens: None,
        },
        stop: StopReason::ToolCalls,
    })
}

pub async fn kernel(root: &Path, provider: Arc<dyn Provider>) -> (Kernel, Arc<FullNodeStore>) {
    kernel_with(root, provider, Tz::UTC, |_| {}).await
}

pub async fn kernel_with(
    root: &Path,
    provider: Arc<dyn Provider>,
    timezone: Tz,
    configure: impl FnOnce(&mut KernelDeps),
) -> (Kernel, Arc<FullNodeStore>) {
    let mut document = configuration();
    document["owner"]["timezone"] = serde_json::json!(timezone);
    kernel_configured(root, provider, document, vec![], configure).await
}

pub async fn kernel_configured(
    root: &Path,
    provider: Arc<dyn Provider>,
    document: serde_json::Value,
    tools: Vec<Arc<dyn Tool>>,
    configure: impl FnOnce(&mut KernelDeps),
) -> (Kernel, Arc<FullNodeStore>) {
    kernel_configured_composer(
        root,
        provider,
        document,
        tools,
        Arc::new(TestComposer),
        configure,
    )
    .await
}

pub async fn kernel_configured_composer(
    root: &Path,
    provider: Arc<dyn Provider>,
    document: serde_json::Value,
    tools: Vec<Arc<dyn Tool>>,
    composer: Arc<dyn Composer>,
    configure: impl FnOnce(&mut KernelDeps),
) -> (Kernel, Arc<FullNodeStore>) {
    let started = started(root, provider, document, tools, composer, configure).await;
    (started.kernel, started.store)
}

/// A node that a test started.
pub struct Started {
    pub kernel: Kernel,
    pub store: Arc<FullNodeStore>,
    pub background: Arc<BackgroundCommands>,
}

/// As [`kernel_configured_composer`], with the owner of the node's commands in the background.
pub async fn started(
    root: &Path,
    provider: Arc<dyn Provider>,
    document: serde_json::Value,
    tools: Vec<Arc<dyn Tool>>,
    composer: Arc<dyn Composer>,
    configure: impl FnOnce(&mut KernelDeps),
) -> Started {
    let runtime = factory_runtime(fixture(provider, ScriptedProvider::new(vec![])));
    runtime.insert(COMPOSER_BYTES, composer_loaded(composer));
    let extra = tools.iter().map(|tool| tool.spec()).collect();
    let (development, registry, store) = scripted_home(root, runtime, document, extra).await;
    let background = background_commands(&store, root);
    let development = Some(development);
    let owner = background.clone();
    let mut deps = kernel_deps_with(root, store.clone(), registry, None, development, owner).await;
    deps.tools.extend(tools);
    configure(&mut deps);
    Started {
        kernel: Kernel::start(deps).await.unwrap(),
        store,
        background,
    }
}

/// A node whose Kernel and Memories follow one registry; the provider serves both uses.
pub async fn kernel_with_memory(
    root: &Path,
    provider: Arc<ScriptedProvider>,
    document: serde_json::Value,
    configure: impl FnOnce(&mut KernelDeps),
) -> (Kernel, Arc<Memories>, Arc<FullNodeStore>) {
    let runtime = factory_runtime(fixture(provider.clone(), provider));
    let (development, registry, store) =
        scripted_home(root, runtime, document, memory_tool_specs().unwrap()).await;
    let memories = open_memories(root, store.clone(), registry.clone()).await;
    let mut deps = kernel_deps(
        root,
        store.clone(),
        registry,
        Some(memories.clone()),
        Some(development),
    )
    .await;
    configure(&mut deps);
    (Kernel::start(deps).await.unwrap(), memories, store)
}

pub async fn finish(rx: &mut LogReader) -> Vec<Entry> {
    tokio::time::timeout(Duration::from_secs(15), async {
        let mut entries = vec![];
        loop {
            let entry = rx
                .next()
                .await
                .unwrap()
                .expect("the Log ended before the Run");
            let ended = matches!(entry.body, EntryBody::RunEnded { .. });
            entries.push(entry);
            if ended {
                return entries;
            }
        }
    })
    .await
    .expect("Run did not end")
}

pub fn vectors(inputs: &[String], dimensions: usize) -> Vec<Vec<f32>> {
    inputs
        .iter()
        .map(|text| {
            let mut vector = vec![0.0f32; dimensions];
            let chars: Vec<_> = text.chars().collect();
            for pair in chars.windows(2) {
                vector[((pair[0] as usize).wrapping_mul(31) + pair[1] as usize) % dimensions] +=
                    1.0;
            }
            let norm = vector.iter().map(|n| n * n).sum::<f32>().sqrt();
            if norm > 0.0 {
                for value in &mut vector {
                    *value /= norm;
                }
            } else {
                vector[0] = 1.0;
            }
            vector
        })
        .collect()
}

pub fn is_reminder(entry: &Entry, id: ScheduleId) -> bool {
    let EntryBody::EventConsumed { event } = &entry.body else {
        return false;
    };
    matches!(event.body, EventBody::Reminder { schedule, .. } if schedule == id)
}

/// Supply the initial factory candidates at the host boundary; reopening only restores.
pub async fn open_registry(
    deps: RegistryDeps,
    mut request: RegistrationRequest,
) -> Result<Arc<Registry>, RegistryError> {
    let first = match Registry::open(deps).await? {
        Startup::Running(registry) => return Ok(registry),
        Startup::First(first) => first,
    };
    for (name, plugin) in first.baseline()?.plugins {
        if plugin.factory.is_some() {
            request
                .plugins
                .entry(name)
                .or_insert(PluginRequest::Factory);
        }
    }
    first.register(request).await
}

/// The latest registration of the Space's intent that the node has followed.
pub async fn latest_registration(registry: &Registry) -> RegistrationId {
    let intent = registry.registered_intent(None).await.unwrap();
    intent.registration().unwrap()
}

/// Tests offer candidates against the same accepted baseline a host would capture.
pub async fn submit(
    registry: &Registry,
    mut request: RegistrationRequest,
) -> Result<Registered, RegistryError> {
    request.base = registry
        .registered_intent(None)
        .await
        .unwrap()
        .registration();
    registry.register(request).await
}

/// `text` as a registration carries it.
pub fn registered_text(text: &str) -> RegisteredText {
    text.to_owned().try_into().unwrap()
}

/// Register only `changes` to the standing instructions, each a path with its new text or none
/// to remove it.
pub async fn register_instructions(
    registry: &Registry,
    changes: &[(&str, Option<&str>)],
) -> Registered {
    let instructions = changes
        .iter()
        .map(|(path, text)| {
            let text = text.map(registered_text);
            (path.parse().unwrap(), FileChange::leaving(text))
        })
        .collect();
    let request = RegistrationRequest {
        instructions,
        initiator: Initiator::Owner { reason: None },
        configuration: None,
        base: None,
        plugins: Default::default(),
    };
    submit(registry, request).await.unwrap()
}

/// The configuration original of `document`, held in `store` as the host holds one before it
/// registers it.
pub async fn configuration_source(
    store: &FullNodeStore,
    document: serde_json::Value,
) -> Configuration {
    let text = toml::to_string(&document).unwrap();
    let source = store.put_blob(text.as_bytes()).await.unwrap();
    Configuration { source, document }
}

/// The number the next registration carries.
pub async fn next_registration(store: &FullNodeStore) -> RegistrationId {
    RegistrationId::after(store.control_plane().await.unwrap().registration)
}

/// A registration numbered `id` that brings only `document` as its configuration, as a proposer
/// other than the registry of `node` offers it to the control plane in that node's name; its
/// configuration original is held in `store`.
pub async fn configuration_registration(
    store: &FullNodeStore,
    node: NodeId,
    id: RegistrationId,
    initiator: Initiator,
    document: serde_json::Value,
) -> Registration {
    Registration {
        id,
        node,
        initiator,
        plugins: Default::default(),
        configuration: Some(configuration_source(store, document).await),
        instructions: Default::default(),
        created_at: chrono::Utc::now(),
    }
}

/// The next registration, which does only `plugins`, as a proposer other than the registry of
/// the node of `store` offers it to the control plane in that node's name.
pub async fn plugin_registration(
    store: &FullNodeStore,
    plugins: impl IntoIterator<Item = (PluginId, PluginChange)>,
) -> Registration {
    Registration {
        id: next_registration(store).await,
        node: store.member().node,
        initiator: Initiator::Owner { reason: None },
        plugins: plugins.into_iter().collect(),
        configuration: None,
        instructions: Default::default(),
        created_at: chrono::Utc::now(),
    }
}

/// What a registration gave one plugin to run.
#[derive(Debug, Clone, PartialEq)]
pub struct GivenCode {
    /// What a reference to it names, unless it is factory code run as itself.
    pub id: GenerationId,
    /// The code the registration chose; none for new settings alone.
    pub code: Option<CodeChoice>,
    /// The settings.
    pub settings: PluginSettings,
}

impl GivenCode {
    /// The component bytes of the source directory it chose.
    pub fn artifact(&self) -> Option<ContentHash> {
        Some(self.code?.directory()?.artifact)
    }
}

/// What a registration gave each plugin to run, in plugin order.
pub trait Gives {
    fn given(&self) -> Vec<GivenCode>;
}

impl Gives for Registration {
    fn given(&self) -> Vec<GivenCode> {
        let plugins = self.plugins.iter();
        plugins
            .filter_map(|(plugin, change)| {
                Some(GivenCode {
                    id: GenerationId {
                        registration: self.id,
                        plugin: *plugin,
                    },
                    code: change.code().copied(),
                    settings: change.settings()?.clone(),
                })
            })
            .collect()
    }
}

impl Gives for Registered {
    fn given(&self) -> Vec<GivenCode> {
        self.registration.given()
    }
}

pub async fn configuration_request(
    store: &FullNodeStore,
    document: serde_json::Value,
) -> RegistrationRequest {
    RegistrationRequest {
        instructions: Default::default(),
        initiator: Initiator::Owner { reason: None },
        configuration: Some(configuration_source(store, document).await),
        base: None,
        plugins: Default::default(),
    }
}

/// A source tree of one file holding `bytes`, held in `store` as the host holds one before it
/// registers it; the address of its manifest.
pub async fn source_tree(store: &FullNodeStore, bytes: &[u8]) -> ContentHash {
    let file = store.put_blob(bytes).await.unwrap();
    let manifest: enco_host::Manifest = [("lib.rs".parse().unwrap(), file)].into_iter().collect();
    store.put_blob(&manifest.encode()).await.unwrap()
}

/// The choice of code that is `bytes`, built from a source tree of their own; `store` holds both.
pub async fn source_code(store: &FullNodeStore, bytes: &[u8]) -> CodeChoice {
    CodeChoice::Directory(SourceDirectory {
        tree: source_tree(store, bytes).await,
        sdk: ContentHash::of(b"sdk"),
        artifact: store.put_artifact(bytes).await.unwrap(),
    })
}

/// A request that registers `bytes` as the code of `name`, built from a source tree of their own
/// that `store` holds.
pub async fn source_request(
    store: &FullNodeStore,
    name: &str,
    bytes: &[u8],
) -> RegistrationRequest {
    RegistrationRequest {
        instructions: Default::default(),
        initiator: Initiator::Owner { reason: None },
        plugins: [(
            name.parse().unwrap(),
            PluginRequest::Code {
                tree: source_tree(store, bytes).await,
                sdk: ContentHash::of(b"sdk"),
                artifact: ArtifactSource::Bytes(bytes.into()),
            },
        )]
        .into(),
        base: None,
        configuration: None,
    }
}

pub fn credential(required: bool) -> Credential {
    Credential {
        name: "service".into(),
        required,
        placements: vec![Placement {
            origin: None,
            location: Location::Header(HeaderPlacement {
                name: "authorization".into(),
                prefix: "Bearer ".into(),
            }),
        }],
    }
}

/// Kernel fixtures expose registry facts; the complete application status is covered by CLI tests.
struct TestStatus(Arc<Registry>);

#[async_trait]
impl Tool for TestStatus {
    fn code(&self) -> NativeCode {
        NativeCode {
            name: "test-status".into(),
            version: "1".into(),
        }
    }
    fn spec(&self) -> ToolSpec {
        self_status_spec()
    }
    fn uses_machine(&self) -> bool {
        true
    }
    async fn call(
        &self,
        _ctx: CallContext,
        _args: serde_json::Map<String, serde_json::Value>,
    ) -> Outcome {
        Outcome::ok(serde_json::json!(self.0.status().await.unwrap().plugins))
    }
}

/// Routes each request to the provider scripted for its model.
pub struct Models(pub std::collections::BTreeMap<&'static str, Arc<dyn Provider>>);

#[async_trait]
impl Provider for Models {
    async fn complete(
        &self,
        settings: &ProviderSettings,
        request: ProviderRequest,
        record: Option<Recording>,
    ) -> Result<Answered, StoreError> {
        self.0[settings.model.as_str()]
            .complete(settings, request, record)
            .await
    }
}

/// Reply candidates: the primary model under two names, which share one combination, then a
/// backup model.
pub fn candidates() -> serde_json::Value {
    let mut document = configuration();
    let endpoints = document["endpoint"].as_object_mut().unwrap();
    let mut primary = endpoints.remove("reply").unwrap();
    primary["model"] = "primary".into();
    let mut backup = primary.clone();
    backup["model"] = "backup".into();
    endpoints.insert("primary-chat".into(), primary.clone());
    endpoints.insert("primary-alias".into(), primary);
    endpoints.insert("backup-chat".into(), backup);
    document["profile"]["default"]["reply"] =
        serde_json::json!(["primary-chat", "primary-alias", "backup-chat"]);
    document
}

/// A provider that, while armed, holds one request until resumed, so a test can act mid-Round.
pub struct PausedProvider {
    pub provider: Arc<ScriptedProvider>,
    /// Only requests for this model are held; any request when absent.
    pub model: Option<&'static str>,
    pub pause: AtomicBool,
    pub entered: Notify,
    pub resume: Notify,
}

impl PausedProvider {
    pub fn new(provider: Arc<ScriptedProvider>, model: Option<&'static str>, armed: bool) -> Self {
        Self {
            provider,
            model,
            pause: AtomicBool::new(armed),
            entered: Notify::new(),
            resume: Notify::new(),
        }
    }
}

#[async_trait]
impl Provider for PausedProvider {
    async fn complete(
        &self,
        settings: &ProviderSettings,
        request: ProviderRequest,
        record: Option<Recording>,
    ) -> Result<Answered, StoreError> {
        if self.model.is_none_or(|model| settings.model == model)
            && self.pause.swap(false, Ordering::SeqCst)
        {
            self.entered.notify_one();
            self.resume.notified().await;
        }
        self.provider.complete(settings, request, record).await
    }
}

/// A provider request held until the test answers it.
pub struct Prompt {
    pub request: ProviderRequest,
    pub answer: tokio::sync::oneshot::Sender<Result<Completion, Failure>>,
}

impl Prompt {
    pub fn respond(self, completion: Result<Completion, Failure>) {
        assert!(self.answer.send(completion).is_ok());
    }

    pub fn contains(&self, text: &str) -> bool {
        self.request
            .messages
            .iter()
            .any(|message| message.joined_text().contains(text))
    }
}

/// A provider that queues each request by model, so concurrent Sessions answer in any order.
pub struct ProviderQueues(pub HashMap<String, tokio::sync::mpsc::UnboundedSender<Prompt>>);

#[async_trait]
impl Provider for ProviderQueues {
    async fn complete(
        &self,
        settings: &ProviderSettings,
        request: ProviderRequest,
        _record: Option<Recording>,
    ) -> Result<Answered, StoreError> {
        let (answer, receive) = tokio::sync::oneshot::channel();
        assert!(
            self.0[&settings.model]
                .send(Prompt { request, answer })
                .is_ok()
        );
        Ok(Answered {
            result: receive.await.unwrap().map_err(CompleteError::from),
            origin: None,
        })
    }
}
