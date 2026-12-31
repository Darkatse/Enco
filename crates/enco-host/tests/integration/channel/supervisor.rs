use super::*;
use enco_host::channel::{ChannelState, ChannelStatus, ChannelSupervisor};
use enco_kernel::{ChannelSettings, Loaded};
use std::collections::BTreeMap;
use tokio_util::sync::CancellationToken;

/// One identification, held until the test answers it.
struct OpenAttempt {
    base_url: BaseUrl,
    code: CodeRef,
    result: oneshot::Sender<Result<(), Fault>>,
}
impl OpenAttempt {
    /// Let the identification reach the account; the mapper code it opened with.
    fn succeed(self) -> CodeRef {
        self.result.send(Ok(())).unwrap();
        self.code
    }
}
struct Mapper {
    adapter: Arc<ControlledChannel>,
    attempts: mpsc::UnboundedSender<OpenAttempt>,
}
#[async_trait]
impl enco_kernel::Channel for Mapper {
    async fn identify(
        &self,
        settings: &ChannelSettings,
        code: CodeRef,
        _store: Arc<dyn Store>,
    ) -> Result<Arc<dyn IdentifiedChannel>, ChannelCallError> {
        let (result, completed) = oneshot::channel();
        self.attempts
            .send(OpenAttempt {
                base_url: settings.base_url.clone(),
                code,
                result,
            })
            .unwrap();
        completed.await.unwrap()?;
        Ok(Arc::new(Identified(self.adapter.clone())))
    }
}
fn loaded(mapper: Arc<Mapper>, provider: Arc<ScriptedProvider>) -> Loaded {
    let mut loaded = fixture(provider.clone(), provider);
    loaded.channel = Some(mapper);
    loaded
}
async fn apply(
    root: &Path,
    development: &enco_host::development::Development,
    registry: &enco_kernel::Registry,
    document: &Value,
) {
    std::fs::write(root.join("config.toml"), toml::to_string(document).unwrap()).unwrap();
    development
        .apply(
            registry,
            Initiator::Owner { reason: None },
            &CancellationToken::new(),
        )
        .await
        .unwrap();
}
/// The statuses once `count` connections are configured and none is still opening, or about to take
/// its account.
async fn statuses(supervisor: &ChannelSupervisor, count: usize) -> Vec<ChannelStatus> {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let statuses = supervisor.status().await.unwrap();
            if statuses.len() == count
                && statuses.iter().all(|status| {
                    let state = &status.state;
                    !matches!(
                        state,
                        ChannelState::Opening { .. } | ChannelState::Standby { .. }
                    )
                })
            {
                return statuses;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap()
}
fn state<'a>(statuses: &'a [ChannelStatus], name: &str) -> &'a ChannelState {
    &statuses
        .iter()
        .find(|status| status.name == name)
        .unwrap()
        .state
}
/// What identification reports while the protocol service refuses connections.
pub(super) fn refused() -> Fault {
    Fault {
        failure: Failure {
            code: code::CHANNEL_NETWORK.into(),
            message: "connection refused".into(),
            retryable: true,
        },
        unknown: false,
        fatal: false,
        retry_after: None,
        origin: None,
    }
}

#[tokio::test]
async fn supervisor_follows_code_generations_after_settlement_and_has_one_owner_per_account() {
    let dir = tempfile::tempdir().unwrap();
    let Traffic {
        adapter,
        updates,
        mut polling,
        mut sending,
        ..
    } = traffic();
    let (attempts, mut openings) = mpsc::unbounded_channel();
    let mapper = Arc::new(Mapper { adapter, attempts });
    let provider = ScriptedProvider::new(vec![
        reply("answer"),
        reply("reply probe"),
        reply("compaction probe"),
    ]);
    let runtime = factory_runtime(loaded(mapper.clone(), provider.clone()));
    runtime.insert(b"replacement channel", loaded(mapper, provider));
    let mut document = configuration();
    document["channel"]["first"] = json!({"plugin": "fixture", "base_url": "https://fixture.invalid", "owner": "owner", "nodes": [NODE]});
    let (development, registry, store) =
        scripted_home(dir.path(), runtime, document.clone(), vec![]).await;
    let background = background_commands(&store, dir.path());
    let kernel = Arc::new(
        Kernel::start(
            kernel_deps_with(
                dir.path(),
                store.clone(),
                registry.clone(),
                None,
                Some(development.clone()),
                background.clone(),
            )
            .await,
        )
        .await
        .unwrap(),
    );
    let secrets = secrets(&[]);
    let supervisor =
        ChannelSupervisor::start(channel_deps(&kernel, &store, &background), secrets.as_ref());
    let original = receive(&mut openings).await.succeed();
    receive(&mut polling).await;
    updates
        .send(vec![update(1, Action::Message("first".into()))])
        .await
        .unwrap();
    receive(&mut polling).await;
    let delivery = receive(&mut sending).await;
    assert_eq!(delivery.text, "answer");
    source_fixture(
        dir.path(),
        &store,
        &development,
        &registry,
        "fixture",
        b"replacement channel",
    )
    .await;
    assert!(openings.try_recv().is_err());
    delivery.result.send(Ok(())).unwrap();
    let replacement = receive(&mut openings).await.succeed();
    assert_ne!(replacement, original);
    assert_eq!(receive(&mut polling).await, json!(1));
    document["channel"]["second"] = document["channel"]["first"].clone();
    apply(dir.path(), &development, &registry, &document).await;
    assert_eq!(receive(&mut openings).await.succeed(), replacement);
    let status = statuses(&supervisor, 2).await;
    assert!(matches!(state(&status, "first"), ChannelState::Running));
    assert!(
        matches!(state(&status, "second"), ChannelState::Duplicate { served_by } if served_by == "first")
    );
    document["channel"].as_object_mut().unwrap().remove("first");
    apply(dir.path(), &development, &registry, &document).await;
    assert_eq!(receive(&mut polling).await, json!(1));
    assert!(matches!(
        statuses(&supervisor, 1).await[0].state,
        ChannelState::Running
    ));
    supervisor.shutdown().await.unwrap();
    kernel.shutdown().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_retrying_opening_holds_up_no_other_connection_and_connects_once_the_service_is_ready() {
    let dir = tempfile::tempdir().unwrap();
    let Traffic {
        adapter,
        mut polling,
        updates: _updates,
        ..
    } = traffic();
    let (attempts, mut openings) = mpsc::unbounded_channel();
    let provider = ScriptedProvider::new(vec![]);
    let mapper = Arc::new(Mapper { adapter, attempts });
    let mut document = configuration();
    for name in ["offline", "ready"] {
        document["channel"][name] = json!({"plugin": "fixture", "base_url": format!("https://{name}.invalid"), "owner": "owner", "nodes": [NODE]});
    }
    let (development, registry, store) = scripted_home(
        dir.path(),
        factory_runtime(loaded(mapper, provider)),
        document.clone(),
        vec![],
    )
    .await;
    let background = background_commands(&store, dir.path());
    let kernel = Arc::new(
        Kernel::start(
            kernel_deps_with(
                dir.path(),
                store.clone(),
                registry.clone(),
                None,
                Some(development.clone()),
                background.clone(),
            )
            .await,
        )
        .await
        .unwrap(),
    );
    let secrets = secrets(&[]);
    let supervisor =
        ChannelSupervisor::start(channel_deps(&kernel, &store, &background), secrets.as_ref());
    let first = receive(&mut openings).await;
    let second = receive(&mut openings).await;
    let (offline, ready) = if first.base_url.url().as_str().contains("offline") {
        (first, second)
    } else {
        (second, first)
    };
    offline.result.send(Err(refused())).unwrap();
    ready.succeed();
    receive(&mut polling).await;
    let retry = receive(&mut openings).await;
    assert!(retry.base_url.url().as_str().contains("offline"));
    let status = supervisor.status().await.unwrap();
    assert!(matches!(
        state(&status, "offline"),
        ChannelState::Opening { retrying: Some(failure) } if failure.reason.contains("connection refused")
    ));
    assert!(matches!(state(&status, "ready"), ChannelState::Running));

    // The account is free once its other connection is removed, while this one still retries.
    document["channel"].as_object_mut().unwrap().remove("ready");
    apply(dir.path(), &development, &registry, &document).await;
    assert!(!retry.result.is_closed());
    retry.succeed();
    receive(&mut polling).await;
    assert!(matches!(
        statuses(&supervisor, 1).await[0].state,
        ChannelState::Running
    ));
    supervisor.shutdown().await.unwrap();
    kernel.shutdown().await.unwrap();
}

#[tokio::test]
async fn a_changed_connection_cancels_its_pending_identification_and_a_rejected_one_stops() {
    let dir = tempfile::tempdir().unwrap();
    let Traffic {
        adapter,
        updates: _updates,
        ..
    } = traffic();
    let (attempts, mut openings) = mpsc::unbounded_channel();
    let provider = ScriptedProvider::new(vec![]);
    let mapper = Arc::new(Mapper { adapter, attempts });
    let mut document = configuration();
    document["channel"]["only"] = json!({"plugin": "fixture", "base_url": "https://only.invalid", "owner": "owner", "nodes": [NODE]});
    let (development, registry, store) = scripted_home(
        dir.path(),
        factory_runtime(loaded(mapper, provider)),
        document.clone(),
        vec![],
    )
    .await;
    let background = background_commands(&store, dir.path());
    let kernel = Arc::new(
        Kernel::start(
            kernel_deps_with(
                dir.path(),
                store.clone(),
                registry.clone(),
                None,
                Some(development.clone()),
                background.clone(),
            )
            .await,
        )
        .await
        .unwrap(),
    );
    let secrets = secrets(&[]);
    let supervisor =
        ChannelSupervisor::start(channel_deps(&kernel, &store, &background), secrets.as_ref());
    let pending = receive(&mut openings).await;
    document["channel"]["only"]["context"] = json!(1);
    apply(dir.path(), &development, &registry, &document).await;
    let replacement = receive(&mut openings).await;
    assert!(pending.result.is_closed());
    let mut rejected = refused();
    rejected.fatal = true;
    rejected.failure.retryable = false;
    rejected.failure.message = "credentials rejected".into();
    replacement.result.send(Err(rejected)).unwrap();
    assert!(matches!(
        &statuses(&supervisor, 1).await[0].state,
        ChannelState::Stopped { failure: Some(failure) } if failure.reason.contains("credentials rejected")
    ));
    assert!(openings.try_recv().is_err());
    supervisor.shutdown().await.unwrap();
    kernel.shutdown().await.unwrap();
}

/// Opens each account with the adapter of its service's host, so two accounts are two identities.
struct ByHost {
    adapters: BTreeMap<String, Arc<ControlledChannel>>,
    attempts: mpsc::UnboundedSender<OpenAttempt>,
}
#[async_trait]
impl enco_kernel::Channel for ByHost {
    async fn identify(
        &self,
        settings: &ChannelSettings,
        code: CodeRef,
        _store: Arc<dyn Store>,
    ) -> Result<Arc<dyn IdentifiedChannel>, ChannelCallError> {
        let (result, completed) = oneshot::channel();
        let host = settings.base_url.url().host_str().unwrap().to_owned();
        self.attempts
            .send(OpenAttempt {
                base_url: settings.base_url.clone(),
                code,
                result,
            })
            .unwrap();
        completed.await.unwrap()?;
        Ok(Arc::new(Identified(self.adapters[&host].clone())))
    }
}

#[tokio::test]
async fn an_account_waits_for_its_secret_and_reconnects_alone_when_it_changes() {
    let dir = tempfile::tempdir().unwrap();
    let (attempts, mut openings) = mpsc::unbounded_channel();
    let mut adapters = BTreeMap::new();
    // Held, so each connection's reads and polls have somewhere to go.
    let mut traffics = Vec::new();
    for name in ["first", "second"] {
        let traffic = traffic_of(name);
        adapters.insert(format!("{name}.invalid"), traffic.adapter.clone());
        traffics.push(traffic);
    }
    let provider = ScriptedProvider::new(vec![]);
    let mut loaded = fixture(provider.clone(), provider);
    loaded.channel = Some(Arc::new(ByHost { adapters, attempts }));
    loaded.credentials = vec![enco_kernel::Credential {
        name: "token".into(),
        required: false,
        placements: vec![enco_kernel::Placement {
            origin: Some("https://fixture.invalid".into()),
            location: enco_kernel::Location::Path(vec!["/bot".into()]),
        }],
    }];
    let mut document = configuration();
    for name in ["first", "second"] {
        let secret = format!("{}_TOKEN", name.to_uppercase());
        document["channel"][name] = json!({
            "plugin": "fixture", "base_url": format!("https://{name}.invalid"), "owner": "owner",
            "nodes": [NODE], "secrets": {"token": secret},
        });
    }
    let (development, registry, store) =
        scripted_home(dir.path(), factory_runtime(loaded), document, vec![]).await;
    let background = background_commands(&store, dir.path());
    let kernel = Arc::new(
        Kernel::start(
            kernel_deps_with(
                dir.path(),
                store.clone(),
                registry,
                None,
                Some(development),
                background.clone(),
            )
            .await,
        )
        .await
        .unwrap(),
    );
    let secrets = secrets(&["SECOND_TOKEN"]);
    let supervisor =
        ChannelSupervisor::start(channel_deps(&kernel, &store, &background), secrets.as_ref());
    let opened = |attempt: OpenAttempt, name: &str| {
        let host = format!("{name}.invalid");
        assert_eq!(attempt.base_url.url().host_str(), Some(host.as_str()));
        attempt.succeed();
    };
    // A missing token is a state of its own, not a failure, and the other account opens.
    opened(receive(&mut openings).await, "second");
    let status = statuses(&supervisor, 2).await;
    assert!(matches!(state(&status, "first"),
        ChannelState::AwaitingSecret { secret } if secret.as_str() == "FIRST_TOKEN"));
    assert!(matches!(state(&status, "second"), ChannelState::Running));

    // Each change of the open set opens, replaces or stops only the account whose token changed.
    // An account replaced by mistake would stay opening, unanswered, and the statuses would never
    // settle.
    let changes: [(&[(&str, u64)], bool); 3] = [
        (&[("FIRST_TOKEN", 1), ("SECOND_TOKEN", 1)], true),
        (&[("FIRST_TOKEN", 2), ("SECOND_TOKEN", 1)], true),
        (&[("SECOND_TOKEN", 1)], false),
    ];
    for (open, opens) in changes {
        secrets.send_replace(open_secrets(open));
        if opens {
            opened(receive(&mut openings).await, "first");
        }
        let status = tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                let status = statuses(&supervisor, 2).await;
                let first = state(&status, "first");
                let settled = if opens {
                    matches!(first, ChannelState::Running)
                } else {
                    matches!(first, ChannelState::AwaitingSecret { .. })
                };
                if settled {
                    return status;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert!(matches!(state(&status, "second"), ChannelState::Running));
        assert!(openings.try_recv().is_err());
    }
    supervisor.shutdown().await.unwrap();
    kernel.shutdown().await.unwrap();
    drop(traffics);
}
