use super::*;
use enco_host::development;

/// An SDK with no sources; builds here are retained, never compiled.
pub fn sdk() -> development::Sdk {
    development::Sdk::new(&[(
        "rust-toolchain.toml",
        b"[toolchain]\nchannel = \"1.99.1\"\n",
    )])
    .unwrap()
}

/// Host-facing tests use the real content store while replacing only the plugin runtime.
pub async fn open_home(
    root: &Path,
    store: Arc<FullNodeStore>,
    deps: RegistryDeps,
    document: serde_json::Value,
) -> (Arc<development::Development>, Arc<Registry>) {
    try_open_home(root, store, deps, document).await.unwrap()
}

/// As `open_home`, giving the failure of a start that does not come up.
pub async fn try_open_home(
    root: &Path,
    store: Arc<FullNodeStore>,
    mut deps: RegistryDeps,
    document: serde_json::Value,
) -> Result<(Arc<development::Development>, Arc<Registry>), Box<development::Failed>> {
    if store.space().created_to() == enco_host::CreatedTo::Found
        && !root.join("config.toml").exists()
    {
        prepare_home(root, &document).await;
    } else {
        development::Development::initialize(root).await.unwrap();
    }
    let manual = development::Manual::new(root, &[], Vec::new(), store.clone()).unwrap();
    let development = development::Development::new(
        home_at(root),
        sdk(),
        development::FactorySources::default(),
        manual,
        store,
        deps.runtime.clone(),
        deps.secrets.clone(),
    );
    deps.host_tool_names.extend(
        development_tool_specs()
            .unwrap()
            .into_iter()
            .map(|spec| spec.name),
    );
    let registry = development.open(deps).await?;
    Ok((development, registry))
}

/// Replace compilation with a retained build, then use the real registration path.
pub async fn source_fixture(
    root: &Path,
    store: &FullNodeStore,
    development: &development::Development,
    registry: &Registry,
    name: &str,
    bytes: &[u8],
) -> Registered {
    let relative = format!("plugins/{name}");
    let directory = root.join(&relative);
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(directory.join("source.txt"), bytes).unwrap();
    retain_build(root, store, &directory, bytes).await;
    let applied = development
        .apply(
            registry,
            Initiator::Owner { reason: None },
            &tokio_util::sync::CancellationToken::new(),
        )
        .await
        .unwrap();
    let registered = applied.registered().unwrap();
    assert!(registered.warnings.is_empty());
    registered
}

pub async fn scripted_home(
    root: &Path,
    runtime: Arc<dyn Runtime>,
    document: serde_json::Value,
    extra_tools: Vec<ToolSpec>,
) -> (
    Arc<development::Development>,
    Arc<Registry>,
    Arc<FullNodeStore>,
) {
    let store = Arc::new(open_store(root).await);
    let mut deps = registry_deps(store.clone(), runtime, FACTORY_BYTES);
    deps.host_tool_names
        .extend(extra_tools.into_iter().map(|spec| spec.name));
    let (development, registry) = open_home(root, store.clone(), deps, document).await;
    (development, registry, store)
}

pub async fn prepare_home(root: &Path, document: &serde_json::Value) {
    std::fs::write(root.join("config.toml"), toml::to_string(document).unwrap()).unwrap();
    development::Development::initialize(root).await.unwrap();
}

pub async fn retain_build(root: &Path, store: &FullNodeStore, directory: &Path, bytes: &[u8]) {
    let source = development::tree::FileTree::read(directory)
        .await
        .unwrap()
        .hash();
    let artifact = store.put_artifact(bytes).await.unwrap();
    // A build stores the source's navigation manual too; an empty file tree stands in for it.
    let manual = store.put_blob(b"{}").await.unwrap();
    let connection = rusqlite::Connection::open(root.join("enco.db")).unwrap();
    connection
        .execute(
            "INSERT OR REPLACE INTO manuals(tree,manual) VALUES (?,?)",
            rusqlite::params![source.to_string(), manual.to_string()],
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO builds(tree,sdk,artifact,toolchain,created_at) VALUES (?,?,?,?,?) ON CONFLICT(tree,sdk) DO UPDATE SET artifact=excluded.artifact,toolchain=excluded.toolchain,created_at=excluded.created_at",
            rusqlite::params![
                source.to_string(),
                sdk().hash().to_string(),
                artifact.to_string(),
                "scripted compiler",
                Utc::now().to_rfc3339()
            ],
        )
        .unwrap();
}

pub async fn current_status(
    root: &Path,
    development: &development::Development,
    kernel: &Kernel,
    store: &FullNodeStore,
    background: &BackgroundCommands,
) -> enco_host::status::Status {
    let host = enco_host::status::Host {
        build: enco_host::status::HostBuild {
            version: "test".into(),
            revision: "fixture".into(),
        },
        home: root.to_owned(),
        machine: machine(),
    };
    enco_host::status::Status::read(&host, development, kernel, store, background, None)
        .await
        .unwrap()
}

/// Add the factory plugin `extra`, built from `loaded`, to the deps a home opens with.
pub fn with_extra(deps: &mut RegistryDeps, runtime: &ScriptedRuntime, loaded: Loaded) {
    runtime.insert(b"extra", loaded);
    deps.factory.push(FactoryPlugin {
        name: "extra".parse().unwrap(),
        id: "01M5TKQCBXJHD1X8JQPFDVEXTR".parse().unwrap(),
        artifact: b"extra",
    });
}

/// The registration of the Space's intent an apply made, if it made one.
pub trait Registers {
    fn registered(self) -> Option<Registered>;
}

impl Registers for development::Applied {
    fn registered(self) -> Option<Registered> {
        match self.space {
            development::SpaceResult::Registered(registered) => Some(*registered),
            development::SpaceResult::Unchanged { .. } => None,
        }
    }
}

/// What a history answer holds, for a scene that knows what it asked for.
pub trait Answers {
    /// The registrations of a page.
    fn registrations(self) -> Vec<RegistrationDetails>;
    /// How the two sides asked for differ.
    fn comparison(self) -> development::Comparison;
}

impl Answers for development::History {
    fn registrations(self) -> Vec<RegistrationDetails> {
        match self {
            Self::Page { registrations, .. } => registrations,
            Self::Registration { .. } | Self::Comparison { .. } => {
                panic!("the answer is no page of the history")
            }
        }
    }

    fn comparison(self) -> development::Comparison {
        match self {
            Self::Registration { comparison, .. } | Self::Comparison { comparison } => comparison,
            Self::Page { .. } => panic!("a page of the history compares nothing"),
        }
    }
}

/// The files that differ in `unit`, both sides of which can be read.
pub fn files(unit: &development::UnitDiff) -> &[development::FileDiff] {
    match &unit.difference {
        development::UnitDifference::Files(files) => files,
        development::UnitDifference::Unavailable(why) => panic!("not compared: {why:?}"),
    }
}
