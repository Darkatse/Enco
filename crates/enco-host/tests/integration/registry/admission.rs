//! What admission lets become a generation, and what a rejection leaves behind.
use super::{fault, loaded, open};
use crate::support::*;
use enco_core::*;
use enco_host::*;
use enco_kernel::*;
use std::sync::Arc;

#[tokio::test]
async fn channel_declarations_require_a_public_group_profile_and_a_mapper() {
    let dir = tempfile::tempdir().unwrap();
    let (kernel, _) = crate::support::kernel(dir.path(), ScriptedProvider::new(vec![])).await;
    let mut document = configuration();
    document["channel"]["chat"] = serde_json::json!({
        "plugin": "fixture", "base_url": "https://chat.example", "owner": "owner", "nodes": [NODE],
        "group_profile": "group",
    });
    let public = serde_json::json!({
        "reply": ["reply"], "compaction": ["compaction"],
        "tools": [], "owner_context": false, "requires_lifeline": false,
    });
    for field in ["missing", "owner_context", "implicit_tools", "memory_tool"] {
        let mut invalid = document.clone();
        if field != "missing" {
            invalid["profile"]["group"] = public.clone();
        }
        match field {
            "owner_context" => invalid["profile"]["group"]["owner_context"] = true.into(),
            "implicit_tools" => {
                invalid["profile"]["group"]
                    .as_object_mut()
                    .unwrap()
                    .remove("tools");
            }
            "memory_tool" => {
                invalid["profile"]["group"]["tools"] =
                    serde_json::json!([memory_tool_specs().unwrap()[0].name])
            }
            _ => {}
        }
        let result = submit(kernel.registry(), configuration_request(invalid)).await;
        assert!(
            matches!(result, Err(RegistryError::Rejected(ref causes))
            if matches!(causes.as_slice(), [Cause::Table(error)] if error.table == "channel.chat")),
            "{field}"
        );
    }
    document["profile"]["group"] = public;
    let result = submit(kernel.registry(), configuration_request(document)).await;
    assert!(matches!(result, Err(RegistryError::Rejected(causes))
        if matches!(causes.as_slice(), [Cause::Use { target: UseRef::Channel { name }, failure, .. }]
            if name == "chat" && failure.message.contains("requires channel"))));
    kernel.shutdown().await.unwrap();
}

#[tokio::test]
async fn nodes_must_name_nodes_of_the_space() {
    let dir = tempfile::tempdir().unwrap();
    let (kernel, _) = crate::support::kernel(dir.path(), ScriptedProvider::new(vec![])).await;
    let mut document = configuration();
    document["endpoint"]["reply"]["nodes"] = serde_json::json!(["elsewhere"]);
    document["channel"]["chat"] = serde_json::json!({
        "plugin": "fixture", "base_url": "https://chat.example", "owner": "owner",
        "nodes": [NODE, "elsewhere"],
    });
    let result = submit(kernel.registry(), configuration_request(document.clone())).await;
    let Err(RegistryError::Rejected(causes)) = result else {
        panic!("a node that is not a member was accepted");
    };
    let tables: std::collections::BTreeSet<_> = causes
        .iter()
        .map(|cause| match cause {
            Cause::Table(error) => error.table.as_str(),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(tables, ["channel.chat", "endpoint.reply"].into());
    // Naming this node is accepted.
    document["endpoint"]["reply"]["nodes"] = serde_json::json!([NODE]);
    document.as_object_mut().unwrap().remove("channel");
    submit(kernel.registry(), configuration_request(document))
        .await
        .unwrap();
    kernel.shutdown().await.unwrap();
}

#[tokio::test]
async fn admission_keeps_configured_exports_connected() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(open_store(dir.path()).await);
    let runtime = Arc::new(ScriptedRuntime::default());
    let provider = ScriptedProvider::new(vec![]);
    let mut factory = loaded(provider.clone());
    factory.credentials = vec![credential(false)];
    runtime.insert(FACTORY_BYTES, factory);
    runtime.insert(b"no-credential", loaded(provider.clone()));
    let mut required = loaded(provider.clone());
    let mut optional = credential(false);
    optional.name = "optional".into();
    let mut token = credential(true);
    token.placements.push(Placement {
        origin: Some("wss://*.gateway.example".into()),
        location: Location::Frame("/token".into()),
    });
    required.credentials = vec![optional, token];
    runtime.insert(b"required", required);
    runtime.insert(
        b"completion-only",
        Loaded {
            lifecycle: Arc::new(ScriptedLifecycle(Ok(()))),
            summary: "completion".into(),
            config_schema: serde_json::json!({}),
            credentials: Vec::new(),
            channel_origins: Vec::new(),
            unavailable: None,
            tools: None,
            composer: None,
            completion: Some(provider),
            embedding: None,
            decision: None,
            channel: None,
        },
    );
    let mut document = configuration();
    document["endpoint"]["embed"]["api_key_env"] = "FIXTURE_KEY".into();
    let registry = open_registry(
        registry_deps(store.clone(), runtime.clone(), FACTORY_BYTES),
        configuration_request(document),
    )
    .await
    .unwrap();
    let before = store.registry().await.unwrap().intent.generations;
    for (bytes, expected_user, expected_endpoint) in [
        (b"completion-only".as_slice(), "memory.embedding", "embed"),
        (b"no-credential", "memory.embedding", "embed"),
        (b"required", "profile default.reply", "reply"),
    ] {
        let result = submit(&registry, source_request("fixture", bytes)).await;
        let Err(RegistryError::Rejected(causes)) = result else {
            panic!("expected admission rejection");
        };
        assert!(
            matches!(causes.as_slice(), [Cause::Use { user, target: UseRef::Endpoint { endpoint }, failure }]
                if user == expected_user
                    && endpoint == expected_endpoint
                    && failure.code == code::PLUGIN_UNAVAILABLE),
            "{causes:?}"
        );
    }
    assert_eq!(store.registry().await.unwrap().intent.generations, before);
    drop(registry);
    // Restoring registered content reports unavailable uses instead of accepting new intent.
    let restored = open_registry(
        registry_deps(store, runtime.clone(), b"required"),
        configuration_request(serde_json::json!({"ignored": true})),
    )
    .await
    .unwrap();
    assert!(restored.view().config.document.get("memory").is_some());
}

#[tokio::test]
async fn unavailable_uses_are_isolated_and_can_be_repaired_through_the_view() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(open_store(dir.path()).await);
    let runtime = Arc::new(ScriptedRuntime::default());
    let provider = ScriptedProvider::new(vec![]);
    runtime.insert(FACTORY_BYTES, loaded(provider.clone()));
    let mut optional = loaded(provider);
    optional.credentials = vec![credential(false)];
    runtime.insert(b"optional", optional);
    let registry = open_registry(
        registry_deps(store, runtime, FACTORY_BYTES),
        configuration_request(configuration()),
    )
    .await
    .unwrap();
    let mut document = configuration();
    document["endpoint"]["embed"]["api_key_env"] = "FIXTURE_KEY".into();
    let mut request = configuration_request(document.clone());
    request.plugins = source_request("fixture", b"optional").plugins;
    let trial = submit(&registry, request)
        .await
        .unwrap()
        .generations
        .remove(0);
    registry
        .report(
            &trial.id.into(),
            Verdict::Failed(super::fault(code::PLUGIN_TRAP)),
            None,
        )
        .await
        .unwrap();
    let status = registry.status().await.unwrap();
    assert!(matches!(status.plugins[0].running, Running::Serving { .. }));
    assert_eq!(status.config.unavailable_uses.len(), 1);
    assert_eq!(status.config.unavailable_uses[0].user, "memory.embedding");
    let reply = fixture_endpoint("fixture");
    assert!(registry.view().exports.completion(&reply, false).is_ok());
    let mut embed = reply.clone();
    embed.name = "embed".into();
    embed.settings.api_key_env = Some("FIXTURE_KEY".into());
    assert!(registry.view().exports.embedding(&embed).is_err());

    document["owner"]["timezone"] = "Europe/Paris".into();
    submit(&registry, configuration_request(document.clone()))
        .await
        .unwrap();
    let before = registry.view().config.registration;
    let mut invalid = document.clone();
    invalid["endpoint"]["new"] = invalid["endpoint"]["reply"].clone();
    invalid["endpoint"]["new"]["api_key_env"] = "FIXTURE_KEY".into();
    invalid["profile"]["default"]["reply"] = serde_json::json!(["reply", "new"]);
    let error = submit(&registry, configuration_request(invalid))
        .await
        .err()
        .unwrap();
    assert!(
        matches!(&error, RegistryError::Rejected(causes)
            if matches!(causes.as_slice(), [Cause::Use { user, target: UseRef::Endpoint { endpoint }, failure }]
                if user == "profile default.reply"
                    && endpoint == "new"
                    && failure.code == code::PLUGIN_UNAVAILABLE)),
        "{error:?}"
    );
    assert_eq!(registry.view().config.registration, before);

    document["endpoint"]["embed"]
        .as_object_mut()
        .unwrap()
        .remove("api_key_env");
    submit(&registry, configuration_request(document))
        .await
        .unwrap();
    let status = registry.status().await.unwrap();
    assert!(status.config.unavailable_uses.is_empty());
    embed.settings.api_key_env = None;
    assert!(registry.view().exports.embedding(&embed).is_ok());
}

#[tokio::test]
async fn initial_configuration_requires_registered_plugins() {
    let runtime = Arc::new(ScriptedRuntime::default());
    runtime.insert(FACTORY_BYTES, loaded(ScriptedProvider::new(vec![])));
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(open_store(dir.path()).await);
    let mut document = configuration();
    document["endpoint"]["reply"]["plugin"] = "missing".into();
    let result = open_registry(
        registry_deps(store, runtime, FACTORY_BYTES),
        configuration_request(document),
    )
    .await;
    let Err(RegistryError::Rejected(causes)) = result else {
        panic!("expected missing plugin rejection");
    };
    assert!(
        matches!(causes.as_slice(), [Cause::UnknownPlugin { user, plugin, .. }]
            if user == "profile default.reply" && plugin.as_str() == "missing"),
        "{causes:?}"
    );
}

#[tokio::test]
async fn a_rejected_registration_writes_neither_a_generation_nor_a_name() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(open_store(dir.path()).await);
    let runtime = Arc::new(ScriptedRuntime::default());
    let provider = ScriptedProvider::new(vec![]);
    runtime.insert(FACTORY_BYTES, loaded(provider.clone()));
    let mut rejected = loaded(provider);
    rejected.lifecycle = Arc::new(ScriptedLifecycle(Err(fault(code::PLUGIN_TRAP))));
    runtime.insert(b"rejected", rejected);
    let registry = open(&store, runtime).await;
    let before = store.registry().await.unwrap().intent.generations;
    assert!(matches!(
        submit(&registry, source_request("new-name", b"rejected")).await,
        Err(RegistryError::Rejected { .. })
    ));
    assert_eq!(store.registry().await.unwrap().intent.generations, before);
    assert_eq!(store.registry().await.unwrap().node.plugins.len(), 2);
}

#[tokio::test]
async fn unrelated_unavailable_plugins_do_not_block_incremental_repairs() {
    let root = tempfile::tempdir().unwrap();
    let runtime = Arc::new(ScriptedRuntime::default());
    let provider = ScriptedProvider::new(vec![]);
    let available = fixture(provider.clone(), provider);
    runtime.insert(FACTORY_BYTES, available.clone());
    runtime.insert(b"optional", available.clone());
    runtime.insert(b"repair", available.clone());
    let store = Arc::new(open_store(root.path()).await);
    let mut document = configuration();
    document["endpoint"]["optional"] = document["endpoint"]["reply"].clone();
    document["endpoint"]["optional"]["plugin"] = "optional".into();
    document["profile"]["default"]["reply"] = serde_json::json!(["reply", "optional"]);
    let factory = FactoryPlugin {
        name: "optional".parse().unwrap(),
        id: PluginId::new(),
        artifact: b"optional",
    };
    let mut deps = registry_deps(store.clone(), runtime.clone(), FACTORY_BYTES);
    deps.factory.push(factory.clone());
    let registry = open_registry(deps, configuration_request(document.clone()))
        .await
        .unwrap();
    drop(registry);
    let mut unavailable = available;
    unavailable.unavailable = Some(Failure {
        code: code::CREDENTIAL_UNAVAILABLE.into(),
        message: "OPTIONAL_KEY is missing".into(),
        retryable: false,
    });
    runtime.insert(b"optional", unavailable);
    let mut deps = registry_deps(store, runtime, FACTORY_BYTES);
    deps.factory.push(factory);
    let registry = open_registry(deps, configuration_request(document.clone()))
        .await
        .unwrap();
    submit(&registry, source_request("fixture", b"repair"))
        .await
        .unwrap();
    document["owner"]["timezone"] = "Europe/Paris".into();
    submit(&registry, configuration_request(document))
        .await
        .unwrap();
    let status = registry.status().await.unwrap();
    let optional = status
        .plugins
        .iter()
        .find(|plugin| plugin.name.as_str() == "optional")
        .unwrap();
    assert!(
        matches!(&optional.running, Running::Unavailable { causes, .. }
        if matches!(causes.as_slice(), [Cause::Environment { failure, .. }]
            if failure.code == code::CREDENTIAL_UNAVAILABLE))
    );
}
