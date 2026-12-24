//! One node registers and another comes to run it: the content crosses on the way, the target
//! is admitted on the node that is to run it, and a node it does not suit stays where it is.
use crate::support::{
    space::{self, apply, caught_up, write_configuration},
    *,
};
use enco_core::*;
use enco_host::{development::SpaceResult, status::AttentionKind};
use enco_kernel::*;

const CUSTOM: &[u8] = b"custom code";

/// Have `node` load `bytes` as a plugin that serves what the fixture does.
fn loads(node: &space::Node, bytes: &[u8]) {
    let provider = ScriptedProvider::new(vec![]);
    node.runtime
        .insert(bytes, fixture(provider.clone(), provider));
}

/// The code `node` runs under `name`, when it serves it.
fn serving(node: &space::Node, name: &str) -> Option<CodeRef> {
    let view = node.kernel.registry().view();
    view.exports
        .active()
        .find(|active| active.name.as_str() == name && active.loaded.is_ok())
        .map(|active| *active.code)
}

/// A plugin one node builds and registers runs on the other, which takes its bytes by address
/// and neither builds them again nor takes them for built with another SDK; new settings for
/// it registered there name the same bytes.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_plugin_built_on_one_node_runs_on_the_other_without_being_built_there() {
    let provider = ScriptedProvider::new(vec![]);
    let (_mesh, first, second) = space::two_nodes(provider.clone(), provider).await;
    for node in [&first, &second] {
        loads(node, CUSTOM);
    }
    let registered = source_fixture(
        first.root(),
        &first.store,
        &first.development,
        first.kernel.registry(),
        "custom",
        CUSTOM,
    )
    .await;
    let built = registered.given()[0].clone();
    let artifact = built.artifact().unwrap();

    let status = caught_up(&second, &first).await;
    assert_eq!(status.followed, registered.registration.id);
    assert!(status.behind.is_none());
    assert_eq!(second.store.artifact(&artifact).await.unwrap(), CUSTOM);
    assert_eq!(serving(&second, "custom"), serving(&first, "custom"));
    assert!(serving(&second, "custom").is_some());

    // The second node's home follows the registered directory by itself, with no local build record.
    space::home_followed(&second, &first).await;
    assert_eq!(
        std::fs::read(second.root().join("plugins/custom/source.txt")).unwrap(),
        CUSTOM
    );
    let (development, _) = second
        .development
        .status(second.kernel.registry())
        .await
        .unwrap();
    assert!(
        !development.plugins["custom"]
            .registered
            .as_ref()
            .unwrap()
            .another_sdk
    );
    let mut document = configuration();
    document["plugin"] = serde_json::json!({"custom": {"config": {"mode": "quiet"}}});
    write_configuration(&second, &document);
    let applied = apply(&second).await;
    assert!(applied.builds.is_empty());
    let settings = applied.registered().unwrap();
    assert_eq!(settings.given()[0].code, None);
    let registered = second.kernel.registry().registered_intent(None).await;
    let source = *registered.unwrap().plugins["custom"].source().unwrap();
    assert!(matches!(
        source,
        CodeSource::Directory { registration, directory }
            if registration == built.id.registration && directory.artifact == artifact
    ));
    // The first node, which leads, follows what the second registered.
    let status = caught_up(&first, &second).await;
    assert_eq!(status.followed, settings.registration.id);
    assert_eq!(serving(&first, "custom"), serving(&second, "custom"));
    second.stop().await;
    first.stop().await;
}

/// A node comes to run what another node registered without anything being asked of it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_node_follows_what_another_registered_by_itself() {
    let provider = ScriptedProvider::new(vec![]);
    let (_mesh, first, second) = space::two_nodes(provider.clone(), provider).await;
    let mut document = configuration();
    document["run"] = serde_json::json!({"max_rounds": 7});
    write_configuration(&second, &document);
    let registered = apply(&second).await.registered().unwrap().registration.id;
    let status = caught_up(&first, &second).await;
    assert_eq!(status.config.running, registered);
    second.stop().await;
    first.stop().await;
}

/// A plugin registered on a node that does not lead reaches the leader with its bytes and its
/// source, and runs there.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_plugin_registered_on_a_follower_runs_on_the_leader() {
    let provider = ScriptedProvider::new(vec![]);
    let (_mesh, first, second) = space::two_nodes(provider.clone(), provider).await;
    for node in [&first, &second] {
        loads(node, CUSTOM);
    }
    let registered = source_fixture(
        second.root(),
        &second.store,
        &second.development,
        second.kernel.registry(),
        "custom",
        CUSTOM,
    )
    .await;
    assert_eq!(registered.registration.node, second.store.member().node);
    let Some(CodeChoice::Directory(directory)) = registered.given()[0].code else {
        panic!("a source directory was registered");
    };

    let status = caught_up(&first, &second).await;
    assert_eq!(status.followed, registered.registration.id);
    assert_eq!(
        first.store.artifact(&directory.artifact).await.unwrap(),
        CUSTOM
    );
    assert!(first.store.get_blob(&directory.tree).await.is_ok());
    assert_eq!(serving(&first, "custom"), serving(&second, "custom"));
    assert!(serving(&first, "custom").is_some());
    second.stop().await;
    first.stop().await;
}

/// A node joins a Space that registered a plugin built elsewhere: it takes the bytes when it
/// first starts, and runs them.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_node_that_joins_takes_what_it_is_to_run_when_it_first_starts() {
    let mesh = Mesh::default();
    let provider = ScriptedProvider::new(vec![]);
    let first = space::founded(&mesh, provider.clone()).await;
    loads(&first, CUSTOM);
    let registered = source_fixture(
        first.root(),
        &first.store,
        &first.development,
        first.kernel.registry(),
        "custom",
        CUSTOM,
    )
    .await;

    let home = tempfile::tempdir().unwrap();
    space::join(&mesh, &first, home.path(), "second").await;
    let runtime = factory_runtime(fixture(provider.clone(), provider.clone()));
    runtime.insert(CUSTOM, fixture(provider.clone(), provider));
    let second = space::start_with(&mesh, home, runtime).await;
    let status = second.kernel.registry().status().await.unwrap();
    assert_eq!(status.followed, registered.registration.id);
    assert_eq!(serving(&second, "custom"), serving(&first, "custom"));
    assert!(serving(&second, "custom").is_some());
    second.stop().await;
    first.stop().await;
}

/// A use in effect on one node alone fails there: the node that registers it is not asked, and
/// the node it is in effect on stays where it was with its standing instructions and says why.
/// An apply there with nothing to register has the node try again, and what the node then
/// registers to repair it takes it through the latest registration.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_node_stays_behind_what_fails_only_there_and_registers_the_repair_itself() {
    let unreachable = Failure {
        code: code::PROVIDER_NETWORK.into(),
        message: "the service cannot be reached from here".into(),
        retryable: false,
    };
    // The use is probed by each try for the registration that brings it: the one the node makes
    // by itself when the registration reaches it, and the one its apply makes.
    let failing = ScriptedProvider::new(vec![Err(unreachable.clone()), Err(unreachable)]);
    // The first node probes it once, when the endpoint takes effect there instead.
    let answering = ScriptedProvider::new(vec![reply("probe")]);
    let (_mesh, first, second) = space::two_nodes(answering, failing).await;
    let before = second.kernel.registry().status().await.unwrap().followed;

    // An endpoint in effect on the second node alone, which the default profile tries first.
    let mut document = configuration();
    let mut extra = document["endpoint"]["reply"].clone();
    extra["model"] = "extra".into();
    extra["nodes"] = serde_json::json!(["second"]);
    document["endpoint"]["extra"] = extra;
    document["profile"]["default"]["reply"] = serde_json::json!(["extra", "reply"]);
    write_configuration(&first, &document);
    std::fs::write(
        first.root().join("AGENTS.md"),
        "Prefer the extra service.\n",
    )
    .unwrap();
    let registered = apply(&first).await.registered().unwrap();
    assert!(registered.probes.is_empty());
    assert!(registered.unfollowed.is_none());

    // The second node's home follows what the first registered while the node itself stays
    // behind, so its apply has nothing to register: it has the node try again, and says that the
    // node still stays.
    space::home_followed(&second, &first).await;
    assert_eq!(
        std::fs::read_to_string(second.root().join("AGENTS.md")).unwrap(),
        "Prefer the extra service.\n"
    );
    let applied = apply(&second).await;
    assert!(matches!(
        applied.space,
        SpaceResult::Unchanged {
            unfollowed: Some(_)
        }
    ));
    let status = second.kernel.registry().status().await.unwrap();
    assert_eq!(status.followed, before);
    let behind = status.behind.unwrap();
    assert_eq!(behind.latest, registered.registration.id);
    assert!(
        matches!(
            &behind.reason,
            RegistryError::Rejected(causes) if matches!(
                &causes[..],
                [Cause::Use { target: ConfigEntry::Endpoint { endpoint }, .. }] if endpoint == "extra"
            )
        ),
        "{}",
        behind.reason
    );
    let view = second.kernel.registry().view();
    assert_eq!(view.config.registration, before);
    assert!(!view.instructions.contains_key(&InstructionsFile::Owner));
    assert_eq!(second.store.unfollowed().await.unwrap().len(), 1);
    let page = second.status().await;
    assert!(
        page.attention()
            .iter()
            .any(|item| matches!(item.kind, AttentionKind::Behind { .. }))
    );
    // The page shows the instructions as registered and as not in effect here yet.
    let owner = &page.development.instructions[&InstructionsFile::Owner];
    assert_eq!(owner.running, None);
    assert_eq!(owner.registered, Some(registered.registration.id));

    // The second node registers that the endpoint is in effect on the first node instead.
    document["endpoint"]["extra"]["nodes"] = serde_json::json!(["first"]);
    write_configuration(&second, &document);
    let repaired = apply(&second).await.registered().unwrap();
    assert!(repaired.unfollowed.is_none());
    let status = second.kernel.registry().status().await.unwrap();
    assert_eq!(status.followed, repaired.registration.id);
    assert!(status.behind.is_none());
    let view = second.kernel.registry().view();
    assert_eq!(view.config.registration, repaired.registration.id);
    assert!(view.instructions.contains_key(&InstructionsFile::Owner));
    let page = second.status().await;
    let owner = &page.development.instructions[&InstructionsFile::Owner];
    assert_eq!(owner.running, Some(registered.registration.id));
    assert_eq!(owner.running, owner.registered);
    second.stop().await;
    first.stop().await;
}

/// An endpoint that moves from one node to another makes its first call from the node it comes
/// to, though the configuration that ran there held the same endpoint.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_endpoint_is_probed_on_the_node_it_newly_takes_effect_on() {
    let answering = || ScriptedProvider::new((0..4).map(|_| reply("probe")).collect());
    let (on_first, on_second) = (answering(), answering());
    let (_mesh, first, second) = space::two_nodes(on_first.clone(), on_second.clone()).await;
    let calls = || [&on_first, &on_second].map(|provider| provider.requests.lock().unwrap().len());
    let mut document = configuration();
    let mut extra = document["endpoint"]["reply"].clone();
    extra["model"] = "extra".into();
    document["endpoint"]["extra"] = extra;
    document["profile"]["default"]["reply"] = serde_json::json!(["extra", "reply"]);
    let started = calls();
    for (nodes, made) in [
        (serde_json::json!(["first"]), [1, 0]),
        (serde_json::json!(["second"]), [1, 1]),
        (serde_json::json!(["first", "second"]), [2, 1]),
    ] {
        document["endpoint"]["extra"]["nodes"] = nodes;
        write_configuration(&first, &document);
        let registered = apply(&first).await.registered().unwrap().registration.id;
        let status = caught_up(&second, &first).await;
        assert_eq!(status.config.running, registered);
        let [on_first, on_second] = calls();
        assert_eq!([on_first - started[0], on_second - started[1]], made);
    }
    second.stop().await;
    first.stop().await;
}
