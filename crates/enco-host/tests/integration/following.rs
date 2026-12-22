//! What a node that does not lead the control plane does: it knows its leader from its own
//! database, runs on while the leader is out of reach, and says what to do when the leader
//! has stopped.
use crate::support::{space, *};
use enco_core::*;
use enco_host::{
    SqliteStore,
    development::*,
    link::{Apart, Unlinked},
    status::{AttentionKind, CallStep, OwnerAction, Said, Step},
};
use enco_kernel::*;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

/// Parted from the leader, a node's own Sessions run on, and what needs the control plane
/// fails with why; its status names the member to reconnect with.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn parted_from_the_leader_sessions_run_on_and_the_control_plane_is_out_of_reach() {
    let second_provider = ScriptedProvider::new(vec![reply("answered")]);
    let founder_provider = ScriptedProvider::new(vec![]);
    let (mesh, first, second) = space::two_nodes(founder_provider, second_provider).await;
    let root = second.kernel.open_session("work").await.unwrap();
    first.follows(&second).await;
    // Part only the direction the second node sends on: it hands nothing to the founder.
    mesh.part(
        second.store.member().node,
        first.store.member().node,
        Apart::Dialing { failed: None },
    );
    // A message to a Session the node holds is answered.
    let mut rx = second.kernel.subscribe(root.id).await.unwrap();
    second
        .kernel
        .submit(root.id, EventId::new(), "hello".into(), Vec::new())
        .await
        .unwrap();
    finish(&mut rx).await;
    // Opening a new root and archiving one of its own fail with `Unreached` naming the founder.
    let error = second.kernel.open_session("new-root").await.err().unwrap();
    assert!(
        matches!(
            error,
            KernelError::Control(enco_kernel::ControlError::Unavailable(
                Unavailable::Unreached { .. }
            ))
        ),
        "{error:?}"
    );
    let error = second
        .kernel
        .archive(&root.id.to_string())
        .await
        .err()
        .unwrap();
    assert!(
        matches!(
            error,
            KernelError::Control(enco_kernel::ControlError::Unavailable(
                Unavailable::Unreached { .. }
            ))
        ),
        "{error:?}"
    );
    let status = second.status().await;
    let unavailable = status.node.unavailable();
    assert!(
        matches!(&unavailable, Some(Unavailable::Unreached { leader }) if leader.as_str() == "first"),
        "{unavailable:?}"
    );
    let situation = status
        .attention()
        .into_iter()
        .find(|item| matches!(item.kind, AttentionKind::ControlPlaneUnavailable { .. }))
        .unwrap();
    assert_eq!(
        situation.next.first,
        [Step::AskOwner(OwnerAction::Reconnect {
            node: "first".parse().unwrap()
        })]
    );
    second.stop().await;
    first.stop().await;
}

/// A store that joined reads who leads the moment `serve` returns, before anything else runs.
#[tokio::test]
async fn a_follower_knows_who_leads_as_soon_as_its_store_serves() {
    let mesh = Mesh::default();
    let first = space::founded(&mesh, ScriptedProvider::new(vec![])).await;
    let second_home = tempfile::tempdir().unwrap();
    space::join(&mesh, &first, second_home.path(), "second").await;
    // One worker on purpose: nothing lets the replica's task run between `serve` and the read,
    // so the read succeeds only because `serve` waited for the replica to publish what its
    // storage holds.
    let root = second_home.path();
    let opened = SqliteStore::open(space::paths(root)).await.unwrap();
    let node = opened.member().node;
    // Parted from the leader, the node can say who leads only from its own database.
    mesh.part(
        node,
        first.store.member().node,
        Apart::Dialing { failed: None },
    );
    let store = opened
        .serve(mesh.link(node), root.join("workspace"))
        .await
        .unwrap();
    assert_eq!(
        store.unavailable().unwrap(),
        Some(Unavailable::Unreached {
            leader: "first".parse().unwrap()
        })
    );
    store.close().await.unwrap();
    first.stop().await;
}

/// A follower whose leader is out of reach still starts when the startup registration of
/// reserved names was not decided; the reserved name waits unregistered.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_follower_out_of_reach_starts_with_a_reserved_name_left_unregistered() {
    let provider = ScriptedProvider::new(vec![]);
    let (_mesh, first, second) = space::two_nodes(provider.clone(), provider).await;
    // The first start is done; the home outlives the node for the restart.
    let home = second.stop().await;
    let root = home.path();
    // A link that reaches no one: the leader is out of reach from the start.
    let opened = SqliteStore::open(space::paths(root)).await.unwrap();
    let store = Arc::new(
        opened
            .serve(Arc::new(Unlinked), root.join("workspace"))
            .await
            .unwrap(),
    );
    let runtime = factory_runtime(fixture(
        ScriptedProvider::new(vec![]),
        ScriptedProvider::new(vec![]),
    ));
    let mut deps = registry_deps(store.clone(), runtime.clone(), FACTORY_BYTES);
    with_extra(
        &mut deps,
        &runtime,
        fixture(ScriptedProvider::new(vec![]), ScriptedProvider::new(vec![])),
    );
    let (_development, registry) = try_open_home(root, store.clone(), deps, configuration())
        .await
        .unwrap();
    let name: PluginName = "extra".parse().unwrap();
    let extra = &registry.registered_intent(None).await.unwrap().plugins[&name];
    assert!(extra.code.is_none() && extra.selected.is_none());
    drop(registry);
    store.close().await.unwrap();
    first.stop().await;
}

/// A registration handed to a leader whose replica has stopped comes back as taken by no one,
/// and the repair asks the owner to restart the leader before registering again. The
/// follower's status lists that the leader says its control plane stopped, with the same
/// restart.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_registration_handed_to_a_stopped_leader_asks_for_a_restart_there() {
    let provider = ScriptedProvider::new(vec![]);
    let (mesh, first, second) = space::two_nodes(provider.clone(), provider).await;
    // Parted in the direction the leader sends on: the registration its replica fails to apply
    // reaches no other member, so the follower's own registration finds its base current.
    mesh.part(
        first.store.member().node,
        second.store.member().node,
        Apart::Dialing { failed: None },
    );
    // The leader's replica stops: a registration of its own fails to apply.
    let sql = rusqlite::Connection::open(first.root().join("enco.db")).unwrap();
    sql.execute_batch("CREATE TRIGGER reject_registration BEFORE INSERT ON registrations BEGIN SELECT RAISE(FAIL, 'registration unavailable'); END").unwrap();
    let registration = configuration_registration(
        &first.store,
        first.store.member().node,
        next_registration(&first.store).await,
        Initiator::Owner { reason: None },
        configuration(),
    )
    .await;
    assert!(matches!(
        first.store.register(CommandId::new(), &registration).await,
        Err(enco_kernel::SubmitError::Control(
            enco_kernel::ControlError::DecisionUnknown { .. }
        ))
    ));

    // The follower's registration is handed to the stopped leader, which takes nothing.
    let mut document = configuration();
    document["run"] = serde_json::json!({"max_rounds": 7});
    std::fs::write(
        second.root().join("config.toml"),
        toml::to_string(&document).unwrap(),
    )
    .unwrap();
    let failed = second
        .development
        .apply(
            second.kernel.registry(),
            Initiator::Owner { reason: None },
            &CancellationToken::new(),
        )
        .await
        .err()
        .unwrap();
    assert!(
        matches!(failed.error.as_ref(),
            DevelopmentError::Registry(RegistryError::Control(
                enco_kernel::ControlError::LeaderTookNothing {
                    leader,
                    cause: NotTaken::Stopped { .. },
                }
            )) if leader.as_str() == "first"),
        "{failed}"
    );
    assert_eq!(
        failed.next().first,
        [
            Step::AskOwner(OwnerAction::RestartNode {
                node: "first".parse().unwrap()
            }),
            Step::Call(CallStep::Register),
        ]
    );
    let page = second.status().await;
    let restart = page
        .attention()
        .into_iter()
        .find_map(|item| match item.kind {
            AttentionKind::OtherNode {
                node,
                says: Said::ControlPlaneStopped { .. },
            } if node.as_str() == "first" => Some(item.next.first),
            _ => None,
        });
    assert_eq!(
        restart.unwrap(),
        [Step::AskOwner(OwnerAction::RestartNode {
            node: "first".parse().unwrap()
        })]
    );
    second.stop().await;
    first.stop().await;
}

/// A registration says which node offered it and, when an Agent did, in which Session: the
/// Session is held by the node that offered, and the other node shows the name the record
/// carries.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_registration_offered_on_another_node_names_the_node_and_the_agents_session() {
    let provider = ScriptedProvider::new(vec![]);
    let (_mesh, first, second) = space::two_nodes(provider.clone(), provider).await;
    let work = second.kernel.open_session("work").await.unwrap();
    let agent = Initiator::Agent {
        session: SessionRef {
            id: work.id,
            name: work.name,
        },
        call: CallId::new(),
        reason: "Allow more rounds".parse().unwrap(),
    };
    let mut document = configuration();
    document["run"] = serde_json::json!({"max_rounds": 7});
    std::fs::write(
        second.root().join("config.toml"),
        toml::to_string(&document).unwrap(),
    )
    .unwrap();
    let registered = second
        .development
        .apply(
            second.kernel.registry(),
            agent.clone(),
            &CancellationToken::new(),
        )
        .await
        .unwrap()
        .registered
        .unwrap()
        .registration;
    assert_eq!(registered.node, second.store.member().node);

    first.follows(&second).await;
    assert!(first.store.session(work.id).await.unwrap().is_none());
    let page = first
        .development
        .history(
            first.kernel.registry(),
            HistoryQuery::List { before: None },
            &CancellationToken::new(),
        )
        .await
        .unwrap();
    let entry = &page.registrations[0];
    assert_eq!(entry.id, registered.id.into());
    assert_eq!(entry.node.as_str(), "second");
    assert_eq!(entry.initiator, agent);
    assert!(
        page.document()
            .contains("by the Agent in `work` on node `second`"),
        "{}",
        page.document()
    );
    assert!(
        first
            .status()
            .await
            .document()
            .contains("by the Agent in `work` on node `second`")
    );
    first.stop().await;
    second.stop().await;
}
