use super::*;
use enco_core::{ContentHash, Initiator};
use enco_host::{
    SystemClock,
    development::{Applied, Development, FactorySources, Manual, Sdk},
};
use enco_kernel::{FactoryPlugin, RegistryDeps};
use std::collections::BTreeSet;

include!(concat!(env!("OUT_DIR"), "/sdk.rs"));
include!(concat!(env!("OUT_DIR"), "/embedded_factory.rs"));

/// Each test host's SDK builds observably different plugins.
const LABEL_FUNCTION: &str =
    "/// Label returned by the test host's SDK.\npub fn test_revision() -> &'static str";
const ECHO: &str = "serde_json::Value::String(echo.text)";
const LABELLED_ECHO: &str =
    r#"serde_json::Value::String(format!("{}{}", enco_sdk::test_revision(), echo.text))"#;
const DIRECT_ARTIFACT: &str = "plugins/sdk-test/target/wasm32-wasip2/release/plugin_sdk_test.wasm";

fn with_label(label: &str) -> Sdk {
    let files = SDK_FILES
        .iter()
        .map(|(path, bytes)| {
            if *path != "src/lib.rs" {
                return (*path, bytes.to_vec());
            }
            let library = std::str::from_utf8(bytes).unwrap();
            let source = format!("{library}\n{LABEL_FUNCTION} {{ {label:?} }}\n");
            (*path, source.into_bytes())
        })
        .collect::<Vec<_>>();
    Sdk::new(
        &files
            .iter()
            .map(|(path, bytes)| (*path, bytes.as_slice()))
            .collect::<Vec<_>>(),
    )
    .unwrap()
}

#[tokio::test]
async fn sdk_upgrades_and_downgrades_compare_built_artifacts_and_unchanged_sdk_skips_cargo() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let server = MockServer::start().await;
    std::fs::write(
        home.join("config.toml"),
        Daemon::config(&server, "openai-compatible"),
    )
    .unwrap();
    support::initialize(home).await;
    support::link_cargo_caches(home, "sdk");
    let runtime = Arc::new(crate::support::runtime(&[]));
    let store = Arc::new(support::open_store(&home.join(".data"), home.join("workspace")).await);
    let (old, registry) = open(home, with_label("one"), store.clone(), runtime.clone()).await;
    old.scaffold(&registry, &"sdk-test".parse().unwrap())
        .await
        .unwrap();
    let source = home.join("plugins/sdk-test/src/lib.rs");
    let text = std::fs::read_to_string(&source)
        .unwrap()
        .replace(ECHO, LABELLED_ECHO);
    std::fs::write(&source, text).unwrap();
    let cancel = CancellationToken::new();
    let first = old
        .apply(&registry, Initiator::Owner { reason: None }, &cancel)
        .await
        .unwrap();
    assert!(!first.builds[0].reused);
    assert_lock_keeps_sdk_versions(home);
    let (plugin, artifact) = chosen(&first);
    let (before, _) = old.status(&registry).await.unwrap();
    build_from_directory(home).await;
    let (after, _) = old.status(&registry).await.unwrap();
    assert_eq!(
        serde_json::to_value(before).unwrap(),
        serde_json::to_value(after).unwrap()
    );
    for _ in 0..enco_kernel::TRIAL_CALLS {
        registry
            .report(
                &enco_core::GenerationCode {
                    id: enco_core::GenerationId {
                        registration: first.space.registered().unwrap().registration.id,
                        plugin,
                    },
                    factory: None,
                }
                .into(),
                enco_kernel::Verdict::Ok,
                None,
            )
            .await
            .unwrap();
    }
    assert!(!another_sdk(&old, &registry).await);
    // Empty build evidence proves the unchanged-source path never invokes Cargo.
    let unchanged = old
        .apply(&registry, Initiator::Owner { reason: None }, &cancel)
        .await
        .unwrap();
    assert!(unchanged.builds.is_empty() && unchanged.space.registered().is_none());
    // Two owners model switching hosts back and forth while retaining the same registry.
    let newer = Development::new(
        enco_core::Home::new(home.into()).unwrap(),
        with_label("two"),
        FactorySources::default(),
        Manual::new(home, &[], Vec::new(), store.clone()).unwrap(),
        store.clone(),
        runtime.clone(),
        Arc::new(tokio::sync::watch::Sender::new(Arc::default())),
    );
    assert!(another_sdk(&newer, &registry).await);
    let upgraded = newer
        .apply(&registry, Initiator::Owner { reason: None }, &cancel)
        .await
        .unwrap();
    assert!(!upgraded.builds[0].reused);
    assert_ne!(chosen(&upgraded).1, artifact);
    assert!(!another_sdk(&newer, &registry).await);
    assert!(another_sdk(&old, &registry).await);
    let downgraded = old
        .apply(&registry, Initiator::Owner { reason: None }, &cancel)
        .await
        .unwrap();
    assert!(downgraded.builds[0].reused);
    assert_eq!(chosen(&downgraded).1, artifact);
    assert!(!another_sdk(&old, &registry).await);
    assert!(
        old.apply(&registry, Initiator::Owner { reason: None }, &cancel)
            .await
            .unwrap()
            .builds
            .is_empty()
    );
}

async fn another_sdk(development: &Development, registry: &enco_kernel::Registry) -> bool {
    development.status(registry).await.unwrap().0.plugins["sdk-test"]
        .registered
        .as_ref()
        .unwrap()
        .another_sdk
}

async fn open(
    home: &Path,
    sdk: Sdk,
    store: Arc<FullNodeStore>,
    runtime: Arc<WasmRuntime>,
) -> (Arc<Development>, Arc<enco_kernel::Registry>) {
    let manual = Manual::new(home, &[], Vec::new(), store.clone()).unwrap();
    let old = Development::new(
        enco_core::Home::new(home.into()).unwrap(),
        sdk,
        FactorySources::default(),
        manual,
        store.clone(),
        runtime.clone(),
        Arc::new(tokio::sync::watch::Sender::new(Arc::default())),
    );
    let registry = old
        .open(RegistryDeps {
            store: store.clone(),
            runtime: runtime.clone(),
            secrets: Arc::new(tokio::sync::watch::Sender::new(Arc::default())),
            host_tool_names: Default::default(),
            lifeline: Default::default(),
            factory: FACTORY
                .iter()
                .map(|&(name, id, artifact)| FactoryPlugin {
                    name: name.parse().unwrap(),
                    id: id.parse().unwrap(),
                    artifact,
                })
                .collect(),
            composer: FACTORY_COMPOSER.parse().unwrap(),
            owners: enco_host::TABLE_OWNERS.into(),
            clock: Arc::new(SystemClock),
        })
        .await
        .unwrap();
    (old, registry)
}

/// An owner's direct `cargo build` in the plugin directory, without Enco's target override.
async fn build_from_directory(home: &Path) {
    // Seed the plugin's own target directory from this scenario's cache, so Cargo only relinks.
    support::copy_directory(
        &home.join(".data/target"),
        &home.join("plugins/sdk-test/target"),
    );
    let output = tokio::process::Command::new("cargo")
        .current_dir(home.join("plugins/sdk-test"))
        .args(["build", "--release", "--message-format=json"])
        .env_remove("CARGO_TARGET_DIR")
        .output()
        .await
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let messages: Vec<Value> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    // The seeded cache already holds the file, so only Cargo's report shows where it built.
    assert!(
        messages
            .iter()
            .filter_map(|message| message["filenames"].as_array())
            .flatten()
            .filter_map(Value::as_str)
            .any(|path| Path::new(path).ends_with(DIRECT_ARTIFACT)),
        "Cargo did not report {DIRECT_ARTIFACT}"
    );
    let directory = home.join("plugins/sdk-test");
    let before = enco_host::development::tree::FileTree::read(&directory)
        .await
        .unwrap()
        .hash();
    std::fs::write(home.join(DIRECT_ARTIFACT), b"ignored build output").unwrap();
    assert_eq!(
        enco_host::development::tree::FileTree::read(&directory)
            .await
            .unwrap()
            .hash(),
        before
    );
}

fn assert_lock_keeps_sdk_versions(home: &Path) {
    let versions = |lock: &str| -> BTreeSet<(String, String)> {
        let lock: toml::Table = toml::from_str(lock).unwrap();
        lock["package"]
            .as_array()
            .unwrap()
            .iter()
            .map(|package| {
                let field = |name: &str| package[name].as_str().unwrap().to_owned();
                (field("name"), field("version"))
            })
            .collect()
    };
    let sdk = versions(std::str::from_utf8(sdk().unwrap().lock().unwrap()).unwrap());
    let plugin =
        versions(&std::fs::read_to_string(home.join("plugins/sdk-test/Cargo.lock")).unwrap());
    let missing: Vec<_> = sdk.difference(&plugin).collect();
    assert!(missing.is_empty(), "first build changed {missing:?}");
}

/// The one plugin `applied` registered code for, and the bytes its directory was built into.
fn chosen(applied: &Applied) -> (PluginId, ContentHash) {
    let registration = &applied.space.registered().unwrap().registration;
    let mut chosen = registration
        .plugins
        .iter()
        .filter_map(|(plugin, change)| Some((*plugin, change.code()?.directory()?.artifact)));
    let one = chosen.next().unwrap();
    assert!(chosen.next().is_none());
    one
}
