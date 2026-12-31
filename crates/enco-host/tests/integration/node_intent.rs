#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "helpers outside #[test] functions fail the test by panicking"
)]
use crate::support::*;
use async_trait::async_trait;
use enco_core::*;
use enco_host::{
    BackgroundCommands, FullNodeStore,
    development::*,
    status::{AttentionKind, CallStep, FixTarget, Status, Step, Steps},
};
use enco_kernel::*;
use std::{
    path::Path,
    sync::{Arc, Mutex},
};
use tokio_util::sync::CancellationToken;

/// What one composition was told of the node: its README, and the variables in effect.
#[derive(Clone, Debug, PartialEq)]
struct Told {
    readme: Option<RegisteredText>,
    variables: Vec<(String, VariableValue, Scope)>,
}

/// Records what each composition is told of the node.
#[derive(Default)]
struct Observed(Mutex<Vec<Told>>);

#[async_trait]
impl Composer for Observed {
    async fn compose(
        &self,
        _: &ComposerOptions,
        input: &ComposeInput,
    ) -> Result<Composition, Failure> {
        let node = &input.owner_context.as_ref().unwrap().node;
        self.0.lock().unwrap().push(Told {
            readme: node.readme.clone(),
            variables: node.environment.iter().cloned().map(described).collect(),
        });
        Ok(Composition::Plan(reply_plan(input)))
    }
}

fn described(variable: Variable) -> (String, VariableValue, Scope) {
    (variable.name.to_string(), variable.value, variable.origin)
}

/// A variable set to `value` by the `[env]` of `origin`.
fn text(name: &str, value: &str, origin: Scope) -> (String, VariableValue, Scope) {
    (name.into(), VariableValue::Text(value.into()), origin)
}

struct Node {
    development: Arc<Development>,
    registry: Arc<Registry>,
    store: Arc<FullNodeStore>,
    background: Arc<BackgroundCommands>,
    kernel: Kernel,
    observed: Arc<Observed>,
}

impl Node {
    /// Start a node on `root`; a new home is registered with `document` as its configuration.
    async fn start(root: &Path, document: serde_json::Value) -> Self {
        let observed = Arc::new(Observed::default());
        let runtime = factory_runtime(fixture(
            ScriptedProvider::new(vec![reply("ok")]),
            ScriptedProvider::new(vec![]),
        ));
        runtime.insert(COMPOSER_BYTES, composer_loaded(observed.clone()));
        let (development, registry, store) = scripted_home(root, runtime, document, vec![]).await;
        let background = background_commands(&store, root);
        let deps = kernel_deps_with(
            root,
            store.clone(),
            registry.clone(),
            None,
            Some(development.clone()),
            background.clone(),
        )
        .await;
        Self {
            development,
            registry,
            store,
            background,
            kernel: Kernel::start(deps).await.unwrap(),
            observed,
        }
    }

    async fn stop(self) {
        shut_down(self.kernel, self.store).await;
    }

    /// What the next Round of the Session `main` is told of the node.
    async fn round(&self) -> Told {
        let session = self.kernel.open_session("main").await.unwrap();
        let mut rx = self.kernel.subscribe(session.id).await.unwrap();
        self.kernel
            .submit(session.id, EventId::new(), "hello".into(), Vec::new())
            .await
            .unwrap();
        finish(&mut rx).await;
        self.observed.0.lock().unwrap().last().cloned().unwrap()
    }

    async fn apply(&self) -> Result<Applied, Box<Failed>> {
        self.development
            .apply(
                &self.registry,
                Initiator::Owner { reason: None },
                &CancellationToken::new(),
            )
            .await
    }

    /// The registration of the node's own intent that this apply makes.
    async fn applied_own(&self) -> NodeRegistered {
        self.apply().await.unwrap().node.unwrap()
    }

    /// The variables in effect on the node.
    fn variables(&self) -> Vec<(String, VariableValue, Scope)> {
        let variables = self.registry.view().variables();
        variables.into_iter().map(described).collect()
    }

    async fn status(&self, root: &Path) -> Status {
        current_status(
            root,
            &self.development,
            &self.kernel,
            &self.store,
            &self.background,
        )
        .await
    }

    async fn rewind(
        &self,
        registration: &str,
        paths: Option<&[&str]>,
        overwrite: bool,
    ) -> Result<Rewound, Box<Failed>> {
        let arguments = RewindArguments {
            registration: registration.parse().unwrap(),
            paths: paths.map(|paths| paths.iter().map(|path| path.parse().unwrap()).collect()),
            overwrite,
        };
        self.development
            .rewind(&self.registry, arguments, &CancellationToken::new())
            .await
    }

    async fn history(&self, query: HistoryQuery) -> Result<History, Box<Failed>> {
        let cancel = CancellationToken::new();
        self.development
            .history(&self.registry, query, &cancel)
            .await
    }

    /// The registrations of both scopes older than `before`, newest first, as they are named.
    async fn listed(&self, before: Option<&str>) -> Vec<String> {
        let before = before.map(|before| before.parse().unwrap());
        let page = self.history(HistoryQuery::List { before }).await.unwrap();
        let named = |entry: &RegistrationDetails| entry.id.to_string();
        page.registrations().iter().map(named).collect()
    }
}

fn write(root: &Path, relative: &str, bytes: impl AsRef<[u8]>) {
    let location = root.join(relative);
    std::fs::create_dir_all(location.parent().unwrap()).unwrap();
    std::fs::write(location, bytes).unwrap();
}

/// Write `node/config.toml` with these variables under `[env]`.
fn write_own_variables(root: &Path, variables: serde_json::Value) {
    let document = serde_json::json!({ "env": variables });
    write(
        root,
        "node/config.toml",
        toml::to_string(&document).unwrap(),
    );
}

fn own(number: u64) -> NodeRegistrationRef {
    NodeRegistrationRef {
        node: NODE.parse().unwrap(),
        number,
    }
}

fn unit(unit: NodeUnit) -> IntentPath {
    IntentPath::Node(unit)
}

/// The next steps of the situation `kind` matches; fails unless exactly one does.
fn expect_situation(status: &Status, kind: impl Fn(&AttentionKind) -> bool) -> Steps {
    let mut matching: Vec<_> = status
        .attention()
        .into_iter()
        .filter(|item| kind(&item.kind))
        .collect();
    assert_eq!(matching.len(), 1);
    matching.remove(0).next
}

#[tokio::test]
async fn a_node_registers_its_own_intent_by_itself_and_its_variables_win() {
    let root = tempfile::tempdir().unwrap();
    let mut document = configuration();
    document["env"] = serde_json::json!({ "SHARED": "space", "BOTH": "space" });
    let node = Node::start(root.path(), document.clone()).await;
    write_own_variables(
        root.path(),
        serde_json::json!({ "BOTH": "node", "OWN": "node" }),
    );
    write(root.path(), "node/README.md", "This machine");

    let applied = node.apply().await.unwrap();
    assert!(applied.space.registered().is_none());
    let registered = applied.node.unwrap();
    assert_eq!(registered.registration, own(1));
    assert!(matches!(
        registered.changes.as_slice(),
        [
            UnitChange::File {
                path: IntentPath::Node(NodeUnit::Configuration),
                change: FileChangeKind::Configuration { sections }
            },
            UnitChange::File {
                path: IntentPath::Node(NodeUnit::Readme),
                change: FileChangeKind::Text
            },
        ] if sections == &["env.BOTH".to_owned(), "env.OWN".to_owned()]
    ));
    let in_effect = vec![
        text("BOTH", "node", Scope::Node),
        text("OWN", "node", Scope::Node),
        text("SHARED", "space", Scope::Space),
    ];
    assert_eq!(node.variables(), in_effect);
    let told = Told {
        readme: Some(registered_text("This machine")),
        variables: in_effect.clone(),
    };
    assert_eq!(node.round().await, told);
    // The control plane has no part in it: its latest registration is still the first.
    assert_eq!(latest_registration(&node.registry).await, RegistrationId(1));
    assert_eq!(node.apply().await.unwrap().node.map(drop), None);

    // A restart restores what the node registered for itself.
    node.stop().await;
    let node = Node::start(root.path(), document).await;
    assert_eq!(node.variables(), in_effect);
    assert_eq!(node.round().await, told);
    node.stop().await;
}

#[tokio::test]
async fn a_nodes_own_registration_stands_when_the_spaces_fails_or_cannot_be_made() {
    let root = tempfile::tempdir().unwrap();
    let node = Node::start(root.path(), configuration()).await;
    write_own_variables(root.path(), serde_json::json!({ "OWN": "one" }));
    let mut rejected = configuration();
    rejected["no_such_table"] = serde_json::json!({});
    write(
        root.path(),
        "config.toml",
        toml::to_string(&rejected).unwrap(),
    );

    let failed = node.apply().await.err().unwrap();
    let Failed::Apply {
        node: Some(stands), ..
    } = &*failed
    else {
        panic!("the node's own registration stands: {failed}");
    };
    assert_eq!(stands.registration, own(1));
    assert!(matches!(
        failed.common(),
        Some(CommonError::Registry(RegistryError::Rejected(causes)))
            if matches!(causes.as_slice(), [Cause::Table { scope: Scope::Space, error }] if error.table == "no_such_table")
    ));
    assert_eq!(failed.code(), code::PLUGIN_REJECTED);
    assert_eq!(node.variables(), [text("OWN", "one", Scope::Node)]);
    assert_eq!(node.listed(None).await, ["test-node:1", "1"]);

    // The control plane stops on the next registration it takes; the node's own goes on.
    write(
        root.path(),
        "config.toml",
        toml::to_string(&configuration()).unwrap(),
    );
    let sql = rusqlite::Connection::open(root.path().join("enco.db")).unwrap();
    sql.execute_batch("CREATE TRIGGER reject_registration BEFORE INSERT ON registrations BEGIN SELECT RAISE(FAIL, 'registration unavailable'); END").unwrap();
    write(root.path(), "AGENTS.md", "Owner");
    write_own_variables(root.path(), serde_json::json!({ "OWN": "two" }));
    let failed = node.apply().await.err().unwrap();
    assert!(matches!(
        &*failed,
        Failed::Apply { node: Some(stands), .. } if stands.registration == own(2)
    ));
    assert!(failed.decision_unknown());
    assert_eq!(node.variables(), [text("OWN", "two", Scope::Node)]);

    std::fs::remove_file(root.path().join("AGENTS.md")).unwrap();
    write_own_variables(root.path(), serde_json::json!({ "OWN": "three" }));
    assert_eq!(node.applied_own().await.registration, own(3));
    assert_eq!(node.variables(), [text("OWN", "three", Scope::Node)]);

    // Stopped, the control plane takes nothing: the Space's half fails and says so.
    write(root.path(), "AGENTS.md", "Owner");
    write_own_variables(root.path(), serde_json::json!({ "OWN": "four" }));
    let failed = node.apply().await.err().unwrap();
    let Failed::Apply {
        node: Some(stands), ..
    } = &*failed
    else {
        panic!("the node's own registration stands: {failed}");
    };
    assert_eq!(stands.registration, own(4));
    assert!(matches!(
        failed.common(),
        Some(CommonError::Registry(RegistryError::Control(
            enco_kernel::ControlError::Unavailable(enco_kernel::Unavailable::Stopped { .. })
        )))
    ));
    assert!(!failed.decision_unknown());
    assert_eq!(node.variables(), [text("OWN", "four", Scope::Node)]);
    node.stop().await;
}

#[tokio::test]
async fn a_nodes_own_configuration_holds_only_the_tables_that_concern_it_alone() {
    let root = tempfile::tempdir().unwrap();
    let node = Node::start(root.path(), configuration()).await;
    let mut shared = configuration();
    shared["env"] = serde_json::json!({ "OWN": "x" });
    write(
        root.path(),
        "node/config.toml",
        toml::to_string(&shared).unwrap(),
    );
    write(root.path(), "AGENTS.md", "Owner");

    let failed = node.apply().await.err().unwrap();
    let Some(CommonError::Registry(RegistryError::Rejected(causes))) = failed.common() else {
        panic!("the registry rejects the table: {failed}");
    };
    let [
        Cause::Table {
            scope: Scope::Node,
            error,
        },
    ] = causes.as_slice()
    else {
        panic!("one table of the node's own is refused: {causes:?}");
    };
    assert!(failed.next().first.contains(&Step::Fix(FixTarget::Table {
        scope: Scope::Node,
        name: error.table.clone(),
    })));
    // Neither half is registered: what the Space's half builds would run without the node's.
    assert_eq!(node.listed(None).await, ["1"]);

    // A file that is no configuration is a fact of the home, which status shows.
    write(root.path(), "node/config.toml", "env = [");
    let failed = node.apply().await.err().unwrap();
    assert_eq!(unusable(&failed, root.path()), ["node/config.toml"]);
    let status = node.status(root.path()).await;
    expect_situation(&status, |kind| {
        matches!(kind, AttentionKind::Unusable { path, .. }
            if *path == unit(NodeUnit::Configuration))
    });
    node.stop().await;
}

/// The entries of the home an apply could not use as they are, relative to the home, in the
/// order it reports them.
fn unusable(failed: &Failed, root: &Path) -> Vec<String> {
    let Failed::Apply {
        cause: ApplyFailure::Unusable(entries),
        ..
    } = failed
    else {
        panic!("entries of the home cannot be used: {failed}");
    };
    let relative = |error: &EntryError| {
        let path = error.path.strip_prefix(root).unwrap();
        path.to_str().unwrap().to_owned()
    };
    entries.iter().map(relative).collect()
}

#[tokio::test]
async fn an_apply_registers_nothing_while_an_entry_of_the_home_cannot_be_used() {
    let root = tempfile::tempdir().unwrap();
    let node = Node::start(root.path(), configuration()).await;
    // The node's own change can be registered; a file every node shares cannot be read.
    write_own_variables(root.path(), serde_json::json!({ "OWN": "one" }));
    let shared = std::fs::read(root.path().join("config.toml")).unwrap();
    write(root.path(), "config.toml", "owner = [");
    let failed = node.apply().await.err().unwrap();
    assert_eq!(unusable(&failed, root.path()), ["config.toml"]);
    assert_eq!(node.listed(None).await, ["1"]);
    assert_eq!(node.variables(), []);

    // Every such entry is reported at once, whichever scope it is in.
    write(root.path(), "node/config.toml", "env = [");
    write(root.path(), "AGENTS.md", [0xff]);
    std::fs::create_dir_all(root.path().join("plugins/BadName")).unwrap();
    let failed = node.apply().await.err().unwrap();
    assert_eq!(
        unusable(&failed, root.path()),
        [
            "config.toml",
            "plugins/BadName",
            "AGENTS.md",
            "node/config.toml"
        ]
    );
    assert_eq!(node.listed(None).await, ["1"]);

    // Once every entry can be used, both scopes register.
    write(root.path(), "config.toml", shared);
    write(root.path(), "AGENTS.md", "Owner");
    std::fs::remove_dir(root.path().join("plugins/BadName")).unwrap();
    write_own_variables(root.path(), serde_json::json!({ "OWN": "one" }));
    let applied = node.apply().await.unwrap();
    assert_eq!(applied.node.unwrap().registration, own(1));
    assert!(applied.space.registered().is_some());
    node.stop().await;
}

#[tokio::test]
async fn builds_get_the_variables_the_node_registers_for_itself_in_the_same_apply() {
    let root = tempfile::tempdir().unwrap();
    // Each configuration names a compiler that is not there, so a build reports the name it
    // was given.
    let compiler = |name: &str| root.path().join(name).to_str().unwrap().to_owned();
    let mut document = configuration();
    document["env"] = serde_json::json!({ "RUSTC": compiler("shared") });
    let node = Node::start(root.path(), document).await;
    write_own_variables(root.path(), serde_json::json!({ "RUSTC": compiler("own") }));
    let source = root.path().join("plugins/unbuilt");
    std::fs::create_dir_all(&source).unwrap();
    std::fs::write(source.join("source.txt"), "never built").unwrap();

    let failed = node.apply().await.err().unwrap();
    let Failed::Apply {
        node: Some(_),
        cause: ApplyFailure::BuildsFailed(failures),
    } = &*failed
    else {
        panic!("the node's own registration stands, and the source does not build: {failed}");
    };
    let [
        BuildFailure::Toolchain {
            problem: ToolchainProblem::NotFound { program },
            ..
        },
    ] = failures.values().collect::<Vec<_>>()[..]
    else {
        panic!("its build finds no compiler: {failed}");
    };
    assert_eq!(*program, compiler("own"));
    assert!(
        failed
            .next()
            .first
            .contains(&Step::Fix(FixTarget::Environment))
    );

    // A `config.toml` the apply brings does not change that: the node's variable is laid
    // over the one it registers.
    let mut brought = configuration();
    brought["env"] = serde_json::json!({ "RUSTC": compiler("brought") });
    write(
        root.path(),
        "config.toml",
        toml::to_string(&brought).unwrap(),
    );
    let failed = node.apply().await.err().unwrap();
    assert!(matches!(
        &*failed,
        Failed::Apply { cause: ApplyFailure::BuildsFailed(failures), .. }
            if matches!(failures.values().collect::<Vec<_>>()[..], [BuildFailure::Toolchain {
                problem: ToolchainProblem::NotFound { program },
                ..
            }] if *program == compiler("own"))
    ));
    node.stop().await;
}

#[tokio::test]
async fn a_new_home_registers_the_nodes_own_intent_before_the_spaces() {
    let root = tempfile::tempdir().unwrap();
    write_own_variables(root.path(), serde_json::json!({ "OWN": "first" }));
    write(root.path(), "node/README.md", "This machine");
    let node = Node::start(root.path(), configuration()).await;

    assert_eq!(node.listed(None).await, ["1", "test-node:1"]);
    assert_eq!(node.variables(), [text("OWN", "first", Scope::Node)]);
    assert_eq!(
        node.round().await.readme,
        Some(registered_text("This machine"))
    );
    assert!(node.status(root.path()).await.attention().is_empty());
    node.stop().await;
}

#[tokio::test]
async fn a_first_start_registers_nothing_until_both_scopes_are_admitted() {
    let root = tempfile::tempdir().unwrap();
    let store = Arc::new(open_store(root.path()).await);
    let start = || {
        let runtime = factory_runtime(fixture(
            ScriptedProvider::new(vec![]),
            ScriptedProvider::new(vec![]),
        ));
        runtime.insert(COMPOSER_BYTES, composer_loaded(Arc::new(TestComposer)));
        let deps = registry_deps(store.clone(), runtime, FACTORY_BYTES);
        try_open_home(root.path(), store.clone(), deps, configuration())
    };
    let rejected = |failed: Box<Failed>| match failed.common() {
        Some(CommonError::Registry(RegistryError::Rejected(causes))) => causes.clone(),
        _ => panic!("the registry rejects a table: {failed}"),
    };

    // The node's own configuration holds a table of the Space's.
    write(root.path(), "node/config.toml", "[memory]\n");
    let causes = rejected(start().await.err().unwrap());
    assert!(matches!(
        causes.as_slice(),
        [Cause::Table { scope: Scope::Node, error }] if error.table == "memory"
    ));

    // The node's own intent is admitted, and the Space's first registration is not.
    write_own_variables(root.path(), serde_json::json!({ "OWN": "draft" }));
    let mut refused = configuration();
    refused["no_such_table"] = serde_json::json!({});
    write(
        root.path(),
        "config.toml",
        toml::to_string(&refused).unwrap(),
    );
    let causes = rejected(start().await.err().unwrap());
    assert!(matches!(
        causes.as_slice(),
        [Cause::Table { scope: Scope::Space, error }] if error.table == "no_such_table"
    ));

    // Neither failed start left a registration: this one is the first, with the node's own
    // intent as the home holds it now, registered before the Space's.
    write_own_variables(root.path(), serde_json::json!({ "OWN": "final" }));
    write(
        root.path(),
        "config.toml",
        toml::to_string(&configuration()).unwrap(),
    );
    let (_development, registry) = start().await.unwrap();
    let registered = registry.history(None, 10).await.unwrap();
    let named: Vec<_> = registered
        .iter()
        .map(|entry| entry.id.to_string())
        .collect();
    assert_eq!(named, ["1", "test-node:1"]);
    let variables = registry.view().variables();
    assert_eq!(
        variables.into_iter().map(described).collect::<Vec<_>>(),
        [text("OWN", "final", Scope::Node)]
    );
    close(store).await;
}

#[tokio::test]
async fn history_holds_both_scopes_as_the_node_committed_them_and_compares_within_one() {
    let root = tempfile::tempdir().unwrap();
    let node = Node::start(root.path(), configuration()).await;
    write_own_variables(root.path(), serde_json::json!({ "OWN": "one" }));
    node.applied_own().await;
    write(root.path(), "AGENTS.md", "Owner one");
    node.apply().await.unwrap().registered().unwrap();
    write_own_variables(root.path(), serde_json::json!({ "OWN": "two" }));
    node.applied_own().await;

    assert_eq!(
        node.listed(None).await,
        ["test-node:2", "2", "test-node:1", "1"]
    );
    let status = node.status(root.path()).await;
    assert!(!status.development.earlier_registrations);
    assert_eq!(node.listed(Some("2")).await, ["test-node:1", "1"]);
    assert_eq!(node.listed(Some("test-node:1")).await, ["1"]);
    // The page before one that does not exist is no page, in either scope.
    for unknown in ["9", "test-node:9"] {
        let before = Some(unknown.parse().unwrap());
        let failed = node.history(HistoryQuery::List { before }).await.err();
        assert!(matches!(
            failed.unwrap().common(),
            Some(CommonError::Registry(
                RegistryError::UnknownRegistration { .. }
            ))
        ));
    }

    let compare = |from: Option<&str>, to: &str| HistoryQuery::Compare {
        from: from.map(|from| from.parse().unwrap()),
        to: to.parse().unwrap(),
    };
    let shown = node.history(compare(None, "test-node:2")).await.unwrap();
    let History::Registration {
        registration,
        comparison,
        ..
    } = shown
    else {
        panic!("one registration is shown");
    };
    assert_eq!(registration.id, own(2).into());
    assert_eq!(
        comparison.from,
        Some(HistoryPoint::Registration(own(1).into()))
    );
    let paths = |comparison: &Comparison| -> Vec<String> {
        let units = comparison.units.iter();
        units.map(|unit| unit.path.to_string()).collect()
    };
    assert_eq!(paths(&comparison), ["node/config.toml"]);

    let mixed = node.history(compare(Some("1"), "test-node:1")).await;
    let failed = mixed.err().unwrap();
    assert!(matches!(
        *failed,
        Failed::History(HistoryFailure::DifferentScopes { .. })
    ));
    assert_eq!(failed.code(), code::TOOL_INVALID_ARGUMENTS);

    // The home is compared with what each scope registers, and discarding takes one call for
    // each scope.
    write(root.path(), "AGENTS.md", "Owner two");
    write_own_variables(root.path(), serde_json::json!({ "OWN": "three" }));
    let unregistered = node.history(compare(None, "home")).await.unwrap();
    let comparison = unregistered.comparison();
    assert_eq!(comparison.from, Some(HistoryPoint::Registered));
    assert!(comparison.shows_unregistered_changes());
    assert_eq!(paths(&comparison), ["AGENTS.md", "node/config.toml"]);
    let discard = |registration: RegistrationRef, path: &str| {
        Step::Call(CallStep::Discard {
            registration,
            paths: vec![path.parse().unwrap()],
        })
    };
    assert_eq!(
        comparison.next().unwrap().alternative.unwrap(),
        [
            discard(RegistrationId(2).into(), "AGENTS.md"),
            discard(own(2).into(), "node/config.toml"),
        ]
    );

    // An unreadable Space directory does not leak into a comparison within the node's own scope.
    write(root.path(), "profiles/two words.md", "invalid name");
    let node_only = node
        .history(compare(Some("home"), "test-node:1"))
        .await
        .unwrap()
        .comparison();
    assert!(node_only.plugins_unreadable.is_none());
    assert!(node_only.profiles_unreadable.is_none());
    assert_eq!(paths(&node_only), ["node/config.toml"]);
    let both = node
        .history(compare(None, "home"))
        .await
        .unwrap()
        .comparison();
    assert!(both.profiles_unreadable.is_some());
    node.stop().await;
}

#[tokio::test]
async fn a_rewind_writes_the_units_of_the_scope_its_registration_is_in() {
    let root = tempfile::tempdir().unwrap();
    let node = Node::start(root.path(), configuration()).await;
    write_own_variables(root.path(), serde_json::json!({ "OWN": "one" }));
    write(root.path(), "node/README.md", "This machine");
    write(root.path(), "AGENTS.md", "Owner one");
    node.apply().await.unwrap();
    let first = std::fs::read(root.path().join("node/config.toml")).unwrap();
    write_own_variables(root.path(), serde_json::json!({ "OWN": "two" }));
    std::fs::remove_file(root.path().join("node/README.md")).unwrap();
    write(root.path(), "AGENTS.md", "Owner two");
    let applied = node.apply().await.unwrap();
    assert!(matches!(
        applied.node.unwrap().changes.as_slice(),
        [
            UnitChange::File {
                path: IntentPath::Node(NodeUnit::Configuration),
                change: FileChangeKind::Configuration { .. }
            },
            UnitChange::File {
                path: IntentPath::Node(NodeUnit::Readme),
                change: FileChangeKind::Removed
            },
        ]
    ));

    // A path of the other scope than the registration's is refused, and says which to use.
    for (registration, path) in [("test-node:1", "AGENTS.md"), ("2", "node/config.toml")] {
        let failed = node
            .rewind(registration, Some(&[path]), false)
            .await
            .err()
            .unwrap();
        assert!(matches!(
            &*failed,
            Failed::Rewind { cause: RewindFailure::OtherScope { path: refused, .. }, .. } if refused.to_string() == path
        ));
        assert_eq!(failed.code(), code::TOOL_INVALID_ARGUMENTS);
    }
    for registration in ["9", "test-node:9", "other:1"] {
        let failed = node.rewind(registration, None, false).await.err().unwrap();
        assert!(matches!(
            failed.common(),
            Some(CommonError::Registry(
                RegistryError::UnknownRegistration { .. } | RegistryError::OtherNode { .. }
            ))
        ));
    }

    let rewound = node.rewind("test-node:1", None, false).await.unwrap();
    assert_eq!(
        rewound.written,
        [unit(NodeUnit::Configuration), unit(NodeUnit::Readme)]
    );
    let held = |relative: &str| std::fs::read(root.path().join(relative)).unwrap();
    assert_eq!(held("node/config.toml"), first);
    assert_eq!(held("node/README.md"), b"This machine");
    // The Space's units stay as they are.
    assert_eq!(held("AGENTS.md"), b"Owner two");
    assert_eq!(node.applied_own().await.registration, own(3));
    // The history holds six registrations by now, one more than the status lists.
    let status = node.status(root.path()).await.development;
    assert_eq!(status.recent_registrations.len(), RECENT_REGISTRATIONS);
    assert!(status.earlier_registrations);

    // Without `overwrite: true`, a rewind keeps an edit no registration holds, even when named.
    write_own_variables(root.path(), serde_json::json!({ "OWN": "edited" }));
    for paths in [None, Some(&["node/config.toml"][..])] {
        let refused = node
            .rewind("test-node:2", paths, false)
            .await
            .err()
            .unwrap();
        assert!(matches!(
            &*refused,
            Failed::Rewind { cause: RewindFailure::Blocked { conflicts, .. }, .. }
                if matches!(conflicts.as_slice(), [conflict]
                    if conflict.path == unit(NodeUnit::Configuration))
        ));
    }
    let overwritten = node
        .rewind("test-node:1", Some(&["node/config.toml"]), true)
        .await
        .unwrap();
    assert_eq!(overwritten.written, [unit(NodeUnit::Configuration)]);
    assert_eq!(held("node/config.toml"), first);
    node.stop().await;
}

#[tokio::test]
async fn status_shows_the_nodes_own_units_and_what_their_differences_call_for() {
    let root = tempfile::tempdir().unwrap();
    let node = Node::start(root.path(), configuration()).await;
    let readme = unit(NodeUnit::Readme);
    write(root.path(), "node/README.md", "This machine");
    let new = expect_situation(
        &node.status(root.path()).await,
        |kind| matches!(kind, AttentionKind::New { path } if *path == readme),
    );
    assert_eq!(new.first, [Step::Call(CallStep::Register)]);
    node.applied_own().await;
    let status = node.status(root.path()).await;
    assert!(status.attention().is_empty());
    let layers = &status.development.node[&NodeUnit::Readme];
    assert_eq!(layers.registered, Some(own(1)));
    assert_eq!(layers.home, HomeState::Registered);
    // The registration shown in full is the latest one listed, which is the node's own.
    let document = status.document(None);
    assert!(
        document.contains(r#"self_history {"to":"test-node:1"}"#),
        "{document}"
    );

    write(root.path(), "node/README.md", "This machine, edited");
    let changed = expect_situation(&node.status(root.path()).await, |kind| {
        matches!(kind, AttentionKind::Unregistered { path, registration }
            if *path == readme && *registration == own(1).into())
    });
    assert_eq!(
        changed.alternative.unwrap(),
        [Step::Call(CallStep::Discard {
            registration: own(1).into(),
            paths: vec![readme.clone()],
        })]
    );

    std::fs::remove_file(root.path().join("node/README.md")).unwrap();
    let removed = expect_situation(&node.status(root.path()).await, |kind| {
        matches!(kind, AttentionKind::FileRemoved { path, registration }
            if *path == readme && *registration == own(1).into())
    });
    assert_eq!(removed.first, [Step::Call(CallStep::RegisterRemoval)]);
    assert_eq!(
        removed.alternative.unwrap(),
        [Step::Call(CallStep::Restore {
            registration: own(1).into(),
            paths: vec![readme.clone()],
        })]
    );
    node.applied_own().await;
    let status = node.status(root.path()).await;
    assert!(status.attention().is_empty());
    assert!(status.development.node.is_empty());
    assert_eq!(node.round().await.readme, None);
    node.stop().await;
}

#[tokio::test]
async fn a_rewind_discards_a_draft_no_registration_holds_in_either_scope() {
    let root = tempfile::tempdir().unwrap();
    let node = Node::start(root.path(), configuration()).await;
    write_own_variables(root.path(), serde_json::json!({ "OWN": "one" }));
    node.apply().await.unwrap();
    for (registration, path) in [("1", "AGENTS.md"), ("test-node:1", "node/README.md")] {
        write(root.path(), path, "draft");
        let refused = node.rewind(registration, Some(&[path]), false).await;
        assert!(matches!(
            *refused.err().unwrap(),
            Failed::Rewind {
                cause: RewindFailure::Blocked { .. },
                ..
            }
        ));
        let rewound = node.rewind(registration, Some(&[path]), true).await;
        assert_eq!(rewound.unwrap().removed, [path.parse().unwrap()]);
        // Once nothing holds the path, it names nothing.
        let unknown = node.rewind(registration, Some(&[path]), true).await;
        assert!(matches!(
            *unknown.err().unwrap(),
            Failed::Rewind {
                cause: RewindFailure::UnknownPath(_),
                ..
            }
        ));
    }
    node.stop().await;
}
