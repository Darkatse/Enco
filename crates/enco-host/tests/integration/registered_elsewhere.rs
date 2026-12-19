//! A node reads what another node registered: the source and the `config.toml` original are
//! asked of the other nodes when the node first reads them. A read that no node answers says
//! who gave no answer, one that every node answers without the content says it is missing, and
//! one that waits for an answer ends when it is cancelled.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "test helpers fail by panicking"
)]
use crate::support::{
    space::{self, apply, write_configuration},
    *,
};
use enco_core::*;
use enco_host::{
    development::*,
    link::{Link, LinkStanding},
    status::{CallStep, OwnerAction, Step},
};
use enco_kernel::*;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

const CUSTOM: &[u8] = b"custom code";
/// Where the plugin the first node registers lives in a home.
const PLUGIN: &str = "plugins/custom";

/// Two nodes, the first of which has registered the plugin `custom` from a directory and then
/// a change of `config.toml`; the second has applied both and holds none of their files.
struct Scene {
    mesh: Mesh,
    first: space::Node,
    second: space::Node,
    /// The registration the Space was founded with, which has no plugin `custom`.
    founding: RegistrationId,
    /// The registration of the plugin.
    plugin: Registered,
    /// The registration of the changed `config.toml`, which is the latest.
    configured: Registered,
}

async fn registered_on_the_first() -> Scene {
    let provider = ScriptedProvider::new(vec![]);
    let (mesh, first, second) = space::two_nodes(provider.clone(), provider.clone()).await;
    for node in [&first, &second] {
        node.runtime
            .insert(CUSTOM, fixture(provider.clone(), provider.clone()));
    }
    let founding = first.kernel.registry().status().await.unwrap().followed;
    let plugin = source_fixture(
        first.root(),
        &first.store,
        &first.development,
        first.kernel.registry(),
        "custom",
        CUSTOM,
    )
    .await;
    let mut document = configuration();
    document["run"] = serde_json::json!({"max_rounds": 7});
    write_configuration(&first, &document);
    let configured = apply(&first).await.registered.unwrap();
    second.follows(&first).await;
    Scene {
        mesh,
        first,
        second,
        founding,
        plugin,
        configured,
    }
}

/// The source tree `registered` registered for its one plugin.
fn source(registered: &Registered) -> ContentHash {
    match registered.generations[0].origin {
        Origin::Directory { source, .. } => source,
        ref other => panic!("a source directory was registered: {other:?}"),
    }
}

/// What `node` finds when it compares its home with `registration`.
async fn compare(
    node: &space::Node,
    registration: RegistrationId,
    cancel: &CancellationToken,
) -> Result<Comparison, Failed> {
    let query = HistoryQuery::Compare {
        from: Some(HistoryPoint::Home),
        to: HistoryPoint::Registration(registration.into()),
    };
    let history = node
        .development
        .history(node.kernel.registry(), query, cancel);
    Ok(history.await?.comparison.unwrap())
}

/// Rewind the home of `node` to `registration`: `paths`, or with none what changed since.
async fn rewind(
    node: &space::Node,
    registration: RegistrationId,
    paths: Option<&[&str]>,
    overwrite: bool,
    cancel: &CancellationToken,
) -> Result<Rewound, Failed> {
    let parsed = |paths: &[&str]| paths.iter().map(|path| path.parse().unwrap()).collect();
    let arguments = RewindArguments {
        registration: registration.into(),
        paths: paths.map(parsed),
        overwrite,
    };
    node.development
        .rewind(node.kernel.registry(), arguments, cancel)
        .await
}

/// How the unit at `path` differs in `comparison`.
fn unit<'a>(comparison: &'a Comparison, path: &str) -> &'a UnitDiff {
    let path: IntentPath = path.parse().unwrap();
    let unit = comparison.units.iter().find(|unit| unit.path == path);
    unit.unwrap_or_else(|| panic!("{path} differs"))
}

/// Why neither reader of `node` reads the plugin as `registration` registered it: the cause
/// its comparison gives for the unit, and the failure of a rewind that names the path. The
/// rewind has written nothing.
async fn unread(node: &space::Node, registration: RegistrationId) -> (ContentFailure, Failed) {
    let cancel = CancellationToken::new();
    let comparison = compare(node, registration, &cancel).await.unwrap();
    let path: IntentPath = PLUGIN.parse().unwrap();
    let mut units = comparison.units.into_iter();
    let compared = units.find(|unit| unit.path == path).unwrap();
    let failed = rewind(node, registration, Some(&[PLUGIN]), false, &cancel).await;
    assert!(!node.root().join(PLUGIN).exists());
    (compared.unavailable.unwrap().cause, failed.err().unwrap())
}

/// The cause of a rewind that could not read what it was to write.
fn unwritten(failed: &Failed) -> &ContentFailure {
    match &*failed.error {
        DevelopmentError::RewindContent { unavailable, .. } => &unavailable.cause,
        other => panic!("the rewind could not read its content: {other}"),
    }
}

/// A node compares its home with a registration another node made, and rewinds to it: the
/// source tree and the `config.toml` original come from the other node, and stay.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_node_compares_and_rewinds_what_another_node_registered() {
    let Scene {
        first,
        second,
        founding,
        plugin,
        configured,
        ..
    } = registered_on_the_first().await;
    let cancel = CancellationToken::new();
    let latest = configured.registration.id;
    let (tree, file) = (source(&plugin), ContentHash::of(CUSTOM));
    let original = configured.configuration.as_ref().unwrap().source;
    for lacked in [tree, file, original] {
        assert!(second.store.held_blob(&lacked).await.unwrap().is_none());
    }

    // A rewind that does not overwrite keeps unregistered edits, so it reads which files the
    // latest registration holds; the home holds none of the plugin, and nothing is written.
    let kept = rewind(&second, founding, None, false, &cancel)
        .await
        .unwrap();
    assert!(kept.written.is_empty() && kept.removed.is_empty());

    let comparison = compare(&second, latest, &cancel).await.unwrap();
    for path in [PLUGIN, "config.toml"] {
        assert!(unit(&comparison, path).unavailable.is_none(), "{path}");
        assert!(!unit(&comparison, path).files.is_empty(), "{path}");
    }
    for held in [tree, file, original] {
        assert!(second.store.held_blob(&held).await.unwrap().is_some());
    }

    let rewound = rewind(
        &second,
        latest,
        Some(&[PLUGIN, "config.toml"]),
        true,
        &cancel,
    );
    assert_eq!(rewound.await.unwrap().written.len(), 2);
    for file in ["plugins/custom/source.txt", "config.toml"] {
        assert_eq!(
            std::fs::read(second.root().join(file)).unwrap(),
            std::fs::read(first.root().join(file)).unwrap(),
            "{file}"
        );
    }
    second.stop().await;
    first.stop().await;
}

/// A node that is out of reach of the one node holding a registration's files says so at
/// once: the comparison names who gave no answer, and a rewind fails with the step that
/// brings the two back into contact before it is repeated.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_read_no_node_answers_names_who_gave_no_answer() {
    let Scene {
        mesh,
        first,
        second,
        plugin,
        ..
    } = registered_on_the_first().await;
    let holder = first.store.member().clone();
    mesh.part(
        second.store.member().node,
        holder.node,
        LinkStanding::Dialing { failed: None },
    );

    // Asking once does not wait for the node to come back into reach.
    let reads = unread(&second, plugin.registration.id);
    let (compared, failed) = tokio::time::timeout(Duration::from_secs(10), reads)
        .await
        .unwrap();

    for cause in [&compared, unwritten(&failed)] {
        assert!(
            matches!(
                cause,
                ContentFailure::Missing { hash, unreached }
                    if *hash == source(&plugin) && unreached[..] == [holder.name.clone()]
            ),
            "{cause:?}"
        );
    }
    let steps = failed.next().first;
    assert_eq!(
        steps[0],
        Step::AskOwner(OwnerAction::Reconnect { node: holder.name })
    );
    assert!(matches!(steps[1], Step::Call(CallStep::Rewind(_))));
    second.stop().await;
    first.stop().await;
}

/// Content that every other node answers it does not hold is missing: no node is named, and
/// repeating the read repairs nothing, so the one step is the owner's.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn content_every_node_answers_it_lacks_is_missing() {
    let Scene {
        first,
        second,
        plugin,
        ..
    } = registered_on_the_first().await;
    let tree = source(&plugin);
    std::fs::remove_file(first.store.blob_path(&tree)).unwrap();

    let (compared, failed) = unread(&second, plugin.registration.id).await;

    for cause in [&compared, unwritten(&failed)] {
        assert!(
            matches!(
                cause,
                ContentFailure::Missing { hash, unreached } if *hash == tree && unreached.is_empty()
            ),
            "{cause:?}"
        );
    }
    let next = failed.next();
    assert_eq!(next.first, [Step::AskOwner(OwnerAction::HostFault)]);
    assert_eq!(next.alternative, None);
    second.stop().await;
    first.stop().await;
}

/// A read that waits for a node's answer ends when it is cancelled, without waiting for the
/// answer: a comparison, and a rewind, which has then written nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_read_that_waits_for_a_node_ends_when_it_is_cancelled() {
    let Scene {
        mesh,
        first,
        second,
        plugin,
        ..
    } = registered_on_the_first().await;
    let registration = plugin.registration.id;
    // The first node stays connected and answers nothing: what is sent to it waits here.
    let silent = mesh.link(first.store.member().node);

    for read in [Read::Compare, Read::Rewind] {
        let cancel = CancellationToken::new();
        let reading = async {
            match read {
                Read::Compare => compare(&second, registration, &cancel).await.err(),
                Read::Rewind => {
                    let rewound = rewind(&second, registration, Some(&[PLUGIN]), false, &cancel);
                    rewound.await.err()
                }
            }
        };
        // The request has reached the node when the read is cancelled, and stays unanswered
        // until the read has ended.
        let cancelling = async {
            let request = silent.incoming().await.unwrap();
            cancel.cancel();
            request
        };
        let ended = async { tokio::join!(reading, cancelling).0 };
        let failed = tokio::time::timeout(Duration::from_secs(10), ended).await;
        let failed = failed.unwrap().unwrap();
        assert!(
            matches!(&*failed.error, DevelopmentError::Cancelled),
            "{}",
            failed.error
        );
    }
    assert!(!second.root().join(PLUGIN).exists());
    second.stop().await;
    first.stop().await;
}

/// Comparing two registrations or rewinding an existing directory fetches only the changed
/// plugin's manifests and the individual files whose addresses differ; unchanged units and
/// unchanged files in the same directory are never fetched.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_node_fetches_only_the_files_that_differ_between_registrations_or_from_home() {
    let provider = ScriptedProvider::new(vec![]);
    let (_mesh, first, second) = space::two_nodes(provider.clone(), provider.clone()).await;
    let (v1_code, v2_code) = (b"plugin v1" as &[u8], b"plugin v2" as &[u8]);
    for node in [&first, &second] {
        for code in [v1_code, v2_code] {
            node.runtime
                .insert(code, fixture(provider.clone(), provider.clone()));
        }
    }
    let (kept_bytes, old_bytes, new_bytes) = (
        b"pub const KEPT: u32 = 1;\n" as &[u8],
        b"pub fn value() -> u32 { 1 }\n" as &[u8],
        b"pub fn value() -> u32 { 2 }\n" as &[u8],
    );
    let dir = first.root().join(PLUGIN);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("kept.rs"), kept_bytes).unwrap();
    std::fs::write(dir.join("changed.rs"), old_bytes).unwrap();
    retain_build(first.root(), &first.store, &dir, v1_code).await;
    let reg_one = apply(&first).await.registered.unwrap();

    std::fs::write(dir.join("changed.rs"), new_bytes).unwrap();
    retain_build(first.root(), &first.store, &dir, v2_code).await;
    let reg_two = apply(&first).await.registered.unwrap();
    second.follows(&first).await;

    let config_original = first
        .kernel
        .registry()
        .status()
        .await
        .unwrap()
        .registered
        .configuration()
        .unwrap()
        .source;
    let kept_hash = ContentHash::of(kept_bytes);
    let old_hash = ContentHash::of(old_bytes);
    let new_hash = ContentHash::of(new_bytes);

    let cancel = CancellationToken::new();
    let diff = second
        .development
        .history(
            second.kernel.registry(),
            HistoryQuery::Compare {
                from: Some(HistoryPoint::Registration(reg_one.registration.id.into())),
                to: HistoryPoint::Registration(reg_two.registration.id.into()),
            },
            &cancel,
        )
        .await
        .unwrap()
        .comparison
        .unwrap();
    assert_eq!(diff.units.len(), 1);
    assert_eq!(diff.units[0].files.len(), 1);
    assert_eq!(diff.units[0].files[0].path, "plugins/custom/changed.rs");
    assert!(second.store.held_blob(&old_hash).await.unwrap().is_some());
    assert!(second.store.held_blob(&new_hash).await.unwrap().is_some());
    assert!(second.store.held_blob(&kept_hash).await.unwrap().is_none());
    assert!(
        second
            .store
            .held_blob(&config_original)
            .await
            .unwrap()
            .is_none()
    );

    // Place the second version in second's home and remove `old_hash` locally so rewind must
    // fetch what changes while still skipping `kept_hash`.
    let second_dir = second.root().join(PLUGIN);
    std::fs::create_dir_all(&second_dir).unwrap();
    std::fs::write(second_dir.join("kept.rs"), kept_bytes).unwrap();
    std::fs::write(second_dir.join("changed.rs"), new_bytes).unwrap();
    std::fs::remove_file(second.store.blob_path(&old_hash)).unwrap();

    let rewound = rewind(
        &second,
        reg_one.registration.id,
        Some(&[PLUGIN]),
        false,
        &cancel,
    )
    .await
    .unwrap();
    assert_eq!(rewound.written, [PLUGIN.parse().unwrap()]);
    assert_eq!(
        std::fs::read(second_dir.join("changed.rs")).unwrap(),
        old_bytes
    );
    assert_eq!(
        std::fs::read(second_dir.join("kept.rs")).unwrap(),
        kept_bytes
    );
    assert!(second.store.held_blob(&old_hash).await.unwrap().is_some());
    assert!(second.store.held_blob(&kept_hash).await.unwrap().is_none());

    second.stop().await;
    first.stop().await;
}

/// One of the two operations that read what a registration stored.
#[derive(Clone, Copy)]
enum Read {
    Compare,
    Rewind,
}
