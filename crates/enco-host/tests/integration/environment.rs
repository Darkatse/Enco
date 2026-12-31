#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "helpers outside #[test] functions fail the test by panicking"
)]
use crate::support::*;
use async_trait::async_trait;
use enco_core::*;
use enco_host::{
    development::{ApplyFailure, BuildFailure, CommonError, Failed, ToolchainProblem},
    status::{AttentionKind, FixTarget, OwnerAction, SecretUser, Step},
};
use enco_kernel::*;
use std::{
    path::Path,
    sync::{Arc, Mutex},
};
use tokio_util::sync::CancellationToken;

/// What one composition was told of its node: the name and the variables.
type Told = Option<(String, Vec<Variable>)>;

/// Records what each composition is told of its node.
#[derive(Default)]
struct Observed(Mutex<Vec<Told>>);

#[async_trait]
impl Composer for Observed {
    async fn compose(
        &self,
        _: &ComposerOptions,
        input: &ComposeInput,
    ) -> Result<Composition, Failure> {
        let node = input.owner_context.as_ref().map(|owner| &owner.node);
        let told = node.map(|node| (node.node.name.to_string(), node.environment.clone()));
        self.0.lock().unwrap().push(told);
        Ok(Composition::Plan(reply_plan(input)))
    }
}

/// A configuration that registers one variable of each kind; the fixture node has `FIXTURE_KEY`
/// open and no secret named `absent`.
fn configuration_with_variables() -> serde_json::Value {
    let mut document = configuration();
    document["env"] = serde_json::json!({
        "ENCO_TEST_TEXT": "registered text",
        "ENCO_TEST_EMPTY": "",
        "ENCO_TEST_TOKEN": { "secret": FIXTURE_SECRET },
        "ENCO_TEST_ABSENT": { "secret": "absent" },
    });
    document
}

/// The variables of `configuration_with_variables` as the fixture node gives them, in name order.
fn variables() -> Vec<Variable> {
    let variable = |name: &str, value| Variable {
        name: name.parse().unwrap(),
        value,
        origin: Scope::Space,
    };
    vec![
        variable(
            "ENCO_TEST_ABSENT",
            VariableValue::Unset("absent".parse().unwrap()),
        ),
        variable("ENCO_TEST_EMPTY", VariableValue::Text(String::new())),
        variable(
            "ENCO_TEST_TEXT",
            VariableValue::Text("registered text".into()),
        ),
        variable(
            "ENCO_TEST_TOKEN",
            VariableValue::Secret(FIXTURE_SECRET.parse().unwrap()),
        ),
    ]
}

async fn run(kernel: &Kernel, session: SessionId) -> Vec<Entry> {
    let mut rx = kernel.subscribe(session).await.unwrap();
    kernel
        .submit(session, EventId::new(), "go".into(), vec![])
        .await
        .unwrap();
    finish(&mut rx).await
}

#[tokio::test]
async fn a_round_with_the_owners_context_is_told_its_node_and_its_commands_get_the_variables() {
    let root = tempfile::tempdir().unwrap();
    let mut document = configuration_with_variables();
    document["profile"]["guest"] = serde_json::json!({
        "reply": ["reply"], "compaction": ["compaction"], "owner_context": false,
    });
    let command =
        r#"printf '%s|%s|%s' "$ENCO_TEST_TEXT" "$ENCO_TEST_TOKEN" "${ENCO_TEST_ABSENT-none}""#;
    let arguments = serde_json::json!({ "command": command }).to_string();
    let provider = ScriptedProvider::new(vec![
        calls(vec![call("shell_exec", &arguments)]),
        reply("done"),
        reply("in safe mode"),
        reply("as a guest"),
    ]);
    let observed = Arc::new(Observed::default());
    let (kernel, store) = kernel_configured_composer(
        root.path(),
        provider,
        document,
        vec![],
        observed.clone(),
        |_| {},
    )
    .await;
    let node = store.node().name.to_string();
    let session = kernel.open_session("main").await.unwrap().id;

    let entries = run(&kernel, session).await;
    let result = entries
        .iter()
        .find_map(|entry| match &entry.body {
            EntryBody::ToolCallSettled {
                result:
                    StoredOutcome {
                        content,
                        outcome: Settlement::Ok,
                        ..
                    },
                ..
            } => Some(content),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        result,
        "Exit code 0.\n\nregistered text|[redacted:FIXTURE_KEY]|none"
    );

    // Safe mode keeps the description; a Session without the owner's context gets none.
    kernel.set_safe_mode(true).await.unwrap();
    run(&kernel, session).await;
    kernel.set_safe_mode(false).await.unwrap();
    kernel
        .set_profile(session, &"guest".parse().unwrap())
        .await
        .unwrap();
    run(&kernel, session).await;
    let told = Some((node, variables()));
    assert_eq!(
        *observed.0.lock().unwrap(),
        [told.clone(), told.clone(), told, None]
    );
    shut_down(kernel, store).await;
}

#[tokio::test]
async fn status_lists_the_variables_and_counts_them_among_the_readers_of_secrets() {
    let root = tempfile::tempdir().unwrap();
    let runtime = factory_runtime(fixture(
        ScriptedProvider::new(vec![]),
        ScriptedProvider::new(vec![]),
    ));
    runtime.insert(COMPOSER_BYTES, composer_loaded(Arc::new(TestComposer)));
    let (development, registry, store) =
        scripted_home(root.path(), runtime, configuration_with_variables(), vec![]).await;
    let background = background_commands(&store, root.path());
    let deps = kernel_deps_with(
        root.path(),
        store.clone(),
        registry,
        None,
        Some(development.clone()),
        background.clone(),
    )
    .await;
    let kernel = Kernel::start(deps).await.unwrap();
    let status = current_status(root.path(), &development, &kernel, &store, &background).await;
    assert_eq!(status.node.environment, variables());
    let reads = |name: &str| SecretUser::Variable(name.parse().unwrap());
    let opened = status
        .node
        .secrets
        .kept
        .iter()
        .find(|kept| kept.secret.name.as_str() == FIXTURE_SECRET)
        .unwrap();
    assert!(opened.readers.contains(&reads("ENCO_TEST_TOKEN")));
    let [missing] = status.node.secrets.missing.as_slice() else {
        panic!("one secret is read and not open");
    };
    assert_eq!(missing.name.as_str(), "absent");
    assert_eq!(missing.readers, [reads("ENCO_TEST_ABSENT")]);
    let attention = status.attention();
    let [situation] = attention.as_slice() else {
        panic!("the missing secret is the one situation");
    };
    assert!(matches!(
        situation.kind,
        AttentionKind::SecretMissing { .. }
    ));
    assert_eq!(
        situation.next.first,
        [Step::AskOwner(OwnerAction::Secret {
            name: "absent".parse().unwrap()
        })]
    );
    let document = status.document(None);
    assert!(
        document.contains(
            "## Environment\n\nThe shell's commands and plugin builds get these on top of what Enco itself runs with. They are registered under `[env]` in `config.toml`, for every node, or in `node/config.toml`, for this node alone, whose entries win.\n\n| Variable | Given | Registered in |\n|---|---|---|\n| `ENCO_TEST_ABSENT` | nothing: secret `absent` is not open on this node | `config.toml` |\n| `ENCO_TEST_EMPTY` | \"\" | `config.toml` |\n| `ENCO_TEST_TEXT` | `registered text` | `config.toml` |\n| `ENCO_TEST_TOKEN` | the value of secret `FIXTURE_KEY` | `config.toml` |\n"
        ),
        "{document}"
    );
    assert!(
        document.contains("Read here by variable `ENCO_TEST_ABSENT`."),
        "{document}"
    );
    shut_down(kernel, store).await;
}

fn write_configuration(root: &Path, document: &serde_json::Value) {
    std::fs::write(root.join("config.toml"), toml::to_string(document).unwrap()).unwrap();
}

/// The table an apply was rejected for, and the fix it names.
fn rejected_table(failed: &Failed) -> (&str, bool) {
    let Some(CommonError::Registry(RegistryError::Rejected(causes))) = failed.common() else {
        panic!("the registration is rejected: {failed}");
    };
    let [Cause::Table { error, .. }] = causes.as_slice() else {
        panic!("one table: {failed}");
    };
    let fix = Step::Fix(FixTarget::Table {
        scope: Scope::Space,
        name: error.table.clone(),
    });
    (&error.table, failed.next().first.contains(&fix))
}

/// A plugin directory whose build would fail if Cargo ran on it.
fn write_unbuilt_source(root: &Path) -> std::path::PathBuf {
    let source = root.join("plugins/unbuilt");
    std::fs::create_dir_all(&source).unwrap();
    std::fs::write(source.join("source.txt"), "never built").unwrap();
    source
}

#[tokio::test]
async fn an_apply_whose_variables_cannot_be_set_is_rejected_for_the_entry_before_it_builds() {
    let root = tempfile::tempdir().unwrap();
    let runtime = factory_runtime(fixture(
        ScriptedProvider::new(vec![]),
        ScriptedProvider::new(vec![]),
    ));
    runtime.insert(COMPOSER_BYTES, composer_loaded(Arc::new(TestComposer)));
    let (development, registry, _store) =
        scripted_home(root.path(), runtime, configuration(), vec![]).await;
    let mut document = configuration();
    document["env"] = serde_json::json!({ "1BAD": "value" });
    write_configuration(root.path(), &document);
    let source = write_unbuilt_source(root.path());
    let cancel = CancellationToken::new();
    let apply = || development.apply(&registry, Initiator::Owner { reason: None }, &cancel);
    let Err(failed) = apply().await else {
        panic!("a variable name that starts with a digit cannot be registered");
    };
    // The rejection the registry gives for any table, in place of a failed build.
    assert_eq!(rejected_table(&failed), ("env.1BAD", true));
    assert_eq!(failed.code(), code::PLUGIN_REJECTED);

    std::fs::remove_dir_all(&source).unwrap();
    document["env"] = serde_json::json!({ "GOOD": "value" });
    write_configuration(root.path(), &document);
    let registered = apply().await.unwrap().registered().unwrap();
    assert_eq!(
        registry.view().variables(),
        [Variable {
            name: "GOOD".parse().unwrap(),
            value: VariableValue::Text("value".into()),
            origin: Scope::Space,
        }]
    );
    assert!(registered.changes.iter().any(
        |change| matches!(change, UnitChange::File { change: FileChangeKind::Configuration { sections }, .. }
                if sections == &["env.GOOD".to_owned()])
    ),);
}

#[tokio::test]
async fn an_apply_that_brings_no_configuration_builds_with_the_variables_that_run() {
    let root = tempfile::tempdir().unwrap();
    let runtime = factory_runtime(fixture(
        ScriptedProvider::new(vec![]),
        ScriptedProvider::new(vec![]),
    ));
    runtime.insert(COMPOSER_BYTES, composer_loaded(Arc::new(TestComposer)));
    // Each configuration names a compiler that is not there, so a build reports the name it
    // was given.
    let compiler = |name: &str| root.path().join(name).to_str().unwrap().to_owned();
    let naming = |name: &str| {
        let mut document = configuration();
        document["env"] = serde_json::json!({ "RUSTC": compiler(name) });
        document
    };
    let (development, registry, _store) =
        scripted_home(root.path(), runtime, naming("first"), vec![]).await;
    let cancel = CancellationToken::new();
    let apply = || development.apply(&registry, Initiator::Owner { reason: None }, &cancel);
    write_configuration(root.path(), &naming("second"));
    apply().await.unwrap().registered().unwrap();
    // The first configuration runs again; `config.toml` still holds the second, which stays
    // registered, so the next apply brings none.
    registry.rollback().await.unwrap();

    write_unbuilt_source(root.path());
    let Err(failed) = apply().await else {
        panic!("neither configuration names a compiler that is there");
    };
    let Failed::Apply {
        cause: ApplyFailure::BuildsFailed(failures),
        ..
    } = &*failed
    else {
        panic!("the source does not build: {failed}");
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
    assert_eq!(*program, compiler("first"));
}
