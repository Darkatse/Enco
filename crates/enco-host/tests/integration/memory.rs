#![expect(
    clippy::unwrap_used,
    reason = "helpers outside #[test] functions fail the test by panicking"
)]
use crate::support;

use async_trait::async_trait;
use enco_core::*;
use enco_host::*;
use enco_kernel::*;
use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use support::*;
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

/// Memory alone; the completion export only satisfies the declared reply use.
async fn open(root: &Path, embedding: Arc<dyn Embedding>) -> (Arc<Memories>, Arc<SqliteStore>) {
    let loaded = fixture(ScriptedProvider::new(vec![]), embedding);
    let (registry, store) = registry_configured(root, loaded, configuration(), vec![]).await;
    (open_memories(root, registry).await, store)
}

async fn send(kernel: &Kernel, session: SessionId, text: &str) {
    let mut rx = kernel.subscribe(session).await.unwrap();
    kernel
        .submit(session, EventId::new(), text.into(), Vec::new())
        .await
        .unwrap();
    let entries = finish(&mut rx).await;
    assert!(matches!(
        entries.last().unwrap().body,
        EntryBody::RunEnded {
            end: RunEnd::Completed,
            ..
        }
    ));
}

#[tokio::test]
async fn memory_tools_correction_forgetting_and_restart_share_the_authority() {
    let dir = tempfile::tempdir().unwrap();
    let provider = ScriptedProvider::new(vec![]);
    let (kernel, memories, store) =
        kernel_with_memory(dir.path(), provider.clone(), configuration(), |_| {}).await;
    let saved = memories
        .save("Owner likes coffee".into(), true)
        .await
        .unwrap();
    let session = kernel.open_session("main").await.unwrap();
    provider.script([
        calls(vec![call(
            "memory_update",
            &serde_json::json!({ "id": saved.id, "text": "Owner likes tea" }).to_string(),
        )]),
        reply("corrected"),
    ]);
    send(&kernel, session.id, "correct my drink").await;
    assert_eq!(
        memories.list().await.unwrap().memories[0].text,
        "Owner likes tea"
    );
    shut_down(kernel, store).await;
    drop(memories);
    provider.script([reply("after restart")]);
    let (kernel, memories, _) =
        kernel_with_memory(dir.path(), provider.clone(), configuration(), |_| {}).await;
    send(&kernel, session.id, "unrelated topic").await;
    assert_eq!(
        memories.list().await.unwrap().memories[0].text,
        "Owner likes tea"
    );
    provider.script([
        calls(vec![call(
            "memory_forget",
            &serde_json::json!({ "id": saved.id }).to_string(),
        )]),
        reply("forgotten"),
    ]);
    send(&kernel, session.id, "forget it").await;
    assert!(memories.list().await.unwrap().memories.is_empty());
    kernel.shutdown().await.unwrap();
}

#[tokio::test]
async fn an_input_without_text_recalls_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let provider = ScriptedProvider::new(vec![reply("seen")]);
    let (kernel, memories, _) =
        kernel_with_memory(dir.path(), provider.clone(), configuration(), |_| {}).await;
    memories
        .save("Owner likes tea".into(), false)
        .await
        .unwrap();
    // Recall would embed the input, and a failed embedding leaves its omission in the plan.
    *provider.embedding_failure.lock().unwrap() = Some(Failure {
        code: "provider.server".into(),
        message: "embedding down".into(),
        retryable: false,
    });
    let image = kernel
        .store_attachment(
            "photo".into(),
            include_bytes!("../../../enco-kernel/src/image/probe.png"),
        )
        .await
        .unwrap();
    let session = kernel.open_session("main").await.unwrap();
    let mut rx = kernel.subscribe(session.id).await.unwrap();
    kernel
        .submit(session.id, EventId::new(), String::new(), vec![image])
        .await
        .unwrap();
    finish(&mut rx).await;
    let plan = kernel.inspect(session.id, None).await.unwrap().plan;
    assert!(
        plan.omitted
            .iter()
            .all(|omission| omission.source != "memory:semantic")
    );
    kernel.shutdown().await.unwrap();
}

#[tokio::test]
async fn recall_uses_current_records_during_embedding_failure_and_rebuilds_derived_data() {
    let dir = tempfile::tempdir().unwrap();
    let provider = ScriptedProvider::new(vec![]);
    let (memories, store) = open(dir.path(), provider.clone()).await;
    let tea = memories
        .save("主人喜欢喝茉莉花茶".into(), false)
        .await
        .unwrap();
    for i in 0..18 {
        memories
            .save(format!("项目 {i} 的会议安排在星期二"), false)
            .await
            .unwrap();
    }
    let cancel = CancellationToken::new();
    let recall = memories.recall("茉莉花茶", 8, &cancel).await.unwrap();
    assert!(recall.memories.iter().any(|m| m.id == tea.id));
    *provider.embedding_failure.lock().unwrap() = Some(Failure {
        code: code::PROVIDER_NETWORK.into(),
        message: "embedding service unavailable".into(),
        retryable: true,
    });
    memories
        .update(tea.id, Some("主人现在喜欢喝普洱茶".into()), None)
        .await
        .unwrap();
    let fresh = memories
        .save("主人最近在学陶艺".into(), false)
        .await
        .unwrap();
    let recall = memories.recall("茶", 20, &cancel).await.unwrap();
    assert!(recall.lexical_only.is_some());
    assert!(recall.unindexed.iter().any(|m| m.id == fresh.id));
    assert!(
        recall
            .unindexed
            .iter()
            .any(|m| m.id == tea.id && m.text.contains("普洱茶"))
    );
    assert!(
        !recall
            .memories
            .iter()
            .chain(&recall.unindexed)
            .any(|m| m.text.contains("茉莉花茶"))
    );
    *provider.embedding_failure.lock().unwrap() = None;
    memories.recall("陶艺", 20, &cancel).await.unwrap();
    assert!(memories.list().await.unwrap().unindexed.is_empty());
    drop(memories);
    close(store).await;
    std::fs::remove_dir_all(dir.path().join("memory-index")).unwrap();
    let (memories, store) = open(dir.path(), provider.clone()).await;
    assert!(memories.list().await.unwrap().unindexed.is_empty());
    drop(memories);
    close(store).await;
    *provider.embedding_failure.lock().unwrap() = Some(Failure {
        code: code::PROVIDER_NETWORK.into(),
        message: "embedding service unavailable".into(),
        retryable: true,
    });
    std::fs::remove_dir_all(dir.path().join("memory-index")).unwrap();
    let (memories, _) = open(dir.path(), provider).await;
    assert_eq!(memories.list().await.unwrap().unindexed.len(), 20);
    assert!(
        !memories
            .recall("陶艺", 8, &cancel)
            .await
            .unwrap()
            .unindexed
            .is_empty()
    );
}

struct GatedEmbedding {
    blocked: AtomicBool,
    entered: Notify,
}

#[async_trait]
impl Embedding for GatedEmbedding {
    async fn embed(
        &self,
        _: &ProviderSettings,
        inputs: Vec<String>,
    ) -> Result<Vec<Vec<f32>>, Failure> {
        if self.blocked.load(Ordering::SeqCst) {
            self.entered.notify_one();
            std::future::pending::<()>().await;
        }
        Ok(vectors(&inputs, 64))
    }
}

#[tokio::test]
async fn cancellation_needs_no_dirty_state_and_writes_do_not_wait_for_embedding() {
    let dir = tempfile::tempdir().unwrap();
    let provider = Arc::new(GatedEmbedding {
        blocked: AtomicBool::new(false),
        entered: Notify::new(),
    });
    let (memories, _) = open(dir.path(), provider.clone()).await;
    let memory = memories.save("old statement".into(), false).await.unwrap();
    provider.blocked.store(true, Ordering::SeqCst);
    let cancel = CancellationToken::new();
    let token = cancel.clone();
    let actor = memories.clone();
    let recall = tokio::spawn(async move { actor.recall("statement", 8, &token).await });
    tokio::time::timeout(Duration::from_secs(10), provider.entered.notified())
        .await
        .unwrap();
    tokio::time::timeout(
        Duration::from_secs(10),
        memories.update(memory.id, Some("corrected statement".into()), None),
    )
    .await
    .unwrap()
    .unwrap();
    cancel.cancel();
    assert!(matches!(recall.await.unwrap(), Err(MemoryError::Cancelled)));
    provider.blocked.store(false, Ordering::SeqCst);
    let result = memories
        .recall("corrected statement", 8, &CancellationToken::new())
        .await
        .unwrap();
    assert!(
        result
            .memories
            .iter()
            .any(|m| m.text == "corrected statement")
    );
    assert!(memories.list().await.unwrap().unindexed.is_empty());
}

#[tokio::test]
async fn live_memory_settings_rebuild_only_the_vector_space_and_recover_invalid_tables() {
    let dir = tempfile::tempdir().unwrap();
    let provider = ScriptedProvider::new(vec![]);
    // The embedding endpoint later names a secret.
    let loaded = || Loaded {
        credentials: vec![credential(false)],
        ..fixture(provider.clone(), provider.clone())
    };
    let mut document = configuration();
    let (registry, store) =
        registry_configured(dir.path(), loaded(), document.clone(), vec![]).await;
    let memories = open_memories(dir.path(), registry.clone()).await;
    let memory = memories
        .save("Owner likes tea".into(), false)
        .await
        .unwrap();
    let cancel = CancellationToken::new();
    memories.recall("tea", 8, &cancel).await.unwrap();
    assert!(memories.list().await.unwrap().unindexed.is_empty());

    let offline = Failure {
        code: code::PROVIDER_NETWORK.into(),
        message: "offline".into(),
        retryable: true,
    };
    for (field, value) in [
        (
            "base_url",
            serde_json::json!("https://another-service.invalid/v1"),
        ),
        ("model", serde_json::json!("another-model")),
        ("options", serde_json::json!({"encoding": "float"})),
        ("dimensions", serde_json::json!(32)),
    ] {
        if field == "dimensions" {
            provider.embedding_dimensions.store(32, Ordering::SeqCst);
        }
        document["endpoint"]["embed"][field] = value.clone();
        let request = configuration_request(&store, document.clone()).await;
        submit(&registry, request).await.unwrap();
        *provider.embedding_failure.lock().unwrap() = Some(offline.clone());
        let recalled = memories.recall("tea", 8, &cancel).await.unwrap();
        assert!(
            recalled.unindexed.iter().any(|row| row.id == memory.id),
            "{field}"
        );
        let identity: serde_json::Value = serde_json::from_slice(
            &std::fs::read(dir.path().join("memory-index/index.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(identity[field], value);
        *provider.embedding_failure.lock().unwrap() = None;
        memories.recall("tea", 8, &cancel).await.unwrap();
        assert!(memories.list().await.unwrap().unindexed.is_empty());
    }

    document["endpoint"]["embed"]["secret"] = FIXTURE_SECRET.into();
    let request = configuration_request(&store, document.clone()).await;
    submit(&registry, request).await.unwrap();
    *provider.embedding_failure.lock().unwrap() = Some(offline);
    assert!(
        memories
            .recall("tea", 8, &cancel)
            .await
            .unwrap()
            .unindexed
            .is_empty()
    );
    drop(memories);
    drop(registry);

    // Model a host upgrade that can no longer interpret one registered host table.
    let mut invalid = document.clone();
    invalid["memory"]["embedding"] = "missing".into();
    register_previous_host_config(store.clone(), loaded(), invalid).await;
    close(store).await;
    let (registry, store) =
        registry_configured(dir.path(), loaded(), document.clone(), vec![]).await;
    assert_eq!(
        registry.status().await.unwrap().config.invalid[0].table,
        "memory"
    );
    let memories = open_memories(dir.path(), registry.clone()).await;
    let recalled = memories.recall("tea", 8, &cancel).await.unwrap();
    assert_eq!(recalled.lexical_only.unwrap().code, code::CONFIG_INVALID);
    assert_eq!(recalled.unindexed[0].id, memory.id);
    *provider.embedding_failure.lock().unwrap() = None;
    submit(&registry, configuration_request(&store, document).await)
        .await
        .unwrap();
    assert!(
        memories
            .recall("tea", 8, &cancel)
            .await
            .unwrap()
            .unindexed
            .is_empty()
    );
    assert!(registry.status().await.unwrap().config.invalid.is_empty());
}

/// Register through the previous host, whose memory table did not declare an endpoint use.
async fn register_previous_host_config(
    store: Arc<SqliteStore>,
    loaded: Loaded,
    document: serde_json::Value,
) {
    let runtime = Arc::new(ScriptedRuntime::default());
    runtime.insert(FACTORY_BYTES, loaded);
    let mut deps = registry_deps(store.clone(), runtime, FACTORY_BYTES);
    deps.owners
        .iter_mut()
        .find(|owner| owner.tables.iter().any(|table| table.name() == "memory"))
        .unwrap()
        .declare = |_, _| Ok(enco_kernel::TableDeclaration::default());
    let registry = open_registry(deps, configuration_request(&store, document.clone()).await)
        .await
        .unwrap();
    submit(&registry, configuration_request(&store, document).await)
        .await
        .unwrap();
}
