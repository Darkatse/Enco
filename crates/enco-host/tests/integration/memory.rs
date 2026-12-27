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
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};
use support::*;
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

/// Memory alone; the completion export only satisfies the declared reply use.
async fn open(root: &Path, embedding: Arc<dyn Embedding>) -> (Arc<Memories>, Arc<FullNodeStore>) {
    let loaded = fixture(ScriptedProvider::new(vec![]), embedding);
    let (registry, store) = registry_configured(root, loaded, configuration(), vec![]).await;
    (open_memories(root, store.clone(), registry).await, store)
}

/// Save a memory that says `text`; its identity.
async fn save(memories: &Memories, text: &str, pinned: bool) -> MemoryId {
    let text = text.parse().unwrap();
    memories.save(CommandId::new(), text, pinned).await.unwrap()
}

/// Correct the memory `id`, which there is, to say `text`.
async fn correct(memories: &Memories, id: MemoryId, text: &str) {
    let text = text.parse().unwrap();
    let corrected = memories
        .update(CommandId::new(), id, Some(text), None)
        .await;
    assert!(corrected.unwrap());
}

/// What `memories` say.
fn texts(memories: &[Memory]) -> Vec<&str> {
    memories.iter().map(|memory| memory.text.as_str()).collect()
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
    let saved = save(&memories, "Owner likes coffee", true).await;
    let session = kernel.open_session("main").await.unwrap();
    provider.script([
        calls(vec![call(
            "memory_update",
            &serde_json::json!({ "id": saved, "text": "Owner likes tea" }).to_string(),
        )]),
        reply("corrected"),
    ]);
    send(&kernel, session.id, "correct my drink").await;
    assert_eq!(
        texts(&memories.list().await.unwrap().memories),
        ["Owner likes tea"]
    );
    shut_down(kernel, store).await;
    drop(memories);
    provider.script([reply("after restart")]);
    let (kernel, memories, _) =
        kernel_with_memory(dir.path(), provider.clone(), configuration(), |_| {}).await;
    send(&kernel, session.id, "unrelated topic").await;
    assert_eq!(
        texts(&memories.list().await.unwrap().memories),
        ["Owner likes tea"]
    );
    provider.script([
        calls(vec![call(
            "memory_forget",
            &serde_json::json!({ "id": saved }).to_string(),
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
    save(&memories, "Owner likes tea", false).await;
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
    let tea = save(&memories, "主人喜欢喝茉莉花茶", false).await;
    for i in 0..18 {
        save(&memories, &format!("项目 {i} 的会议安排在星期二"), false).await;
    }
    let cancel = CancellationToken::new();
    let recall = memories.recall("茉莉花茶", &cancel).await.unwrap();
    assert!(recall.keywords_only.is_none());
    assert_eq!(recall.memories[0].id, tea);
    *provider.embedding_failure.lock().unwrap() = Some(Failure {
        code: code::PROVIDER_NETWORK.into(),
        message: "embedding service unavailable".into(),
        retryable: true,
    });
    correct(&memories, tea, "主人现在喜欢喝普洱茶").await;
    let fresh = save(&memories, "主人最近在学陶艺", false).await;
    let recall = memories.recall("普洱茶", &cancel).await.unwrap();
    assert!(recall.keywords_only.is_some());
    let said = texts(&recall.memories);
    assert_eq!(said[..2], ["主人现在喜欢喝普洱茶", "主人最近在学陶艺"]);
    assert!(!said.iter().any(|text| text.contains("茉莉花茶")));
    assert_eq!(memories.list().await.unwrap().unindexed, [fresh, tea]);
    *provider.embedding_failure.lock().unwrap() = None;
    memories.recall("陶艺", &cancel).await.unwrap();
    assert!(memories.list().await.unwrap().unindexed.is_empty());
    drop(memories);
    close(store).await;
    std::fs::remove_dir_all(dir.path().join("memory-index")).unwrap();
    let (memories, store) = open(dir.path(), provider.clone()).await;
    let recall = memories.recall("陶艺", &cancel).await.unwrap();
    assert!(recall.keywords_only.is_none());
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
    let recall = memories.recall("陶艺", &cancel).await.unwrap();
    assert_eq!(recall.memories[0].id, fresh);
}

/// A node that never had a vector of a memory still finds it by its words, however many were saved
/// after it; those that share no word with the input come after it, the latest first.
#[tokio::test]
async fn a_memory_without_a_vector_is_found_by_its_words() {
    let dir = tempfile::tempdir().unwrap();
    let provider = ScriptedProvider::new(vec![]);
    *provider.embedding_failure.lock().unwrap() = Some(Failure {
        code: code::PROVIDER_NETWORK.into(),
        message: "embedding service unavailable".into(),
        retryable: true,
    });
    let (memories, _) = open(dir.path(), provider).await;
    save(&memories, "主人喜欢喝茉莉花茶", false).await;
    save(
        &memories,
        "Emma, the owner's sister, lives in Boston",
        false,
    )
    .await;
    for i in 0..30 {
        save(&memories, &format!("项目 {i} 的会议安排在星期二"), false).await;
    }
    let cancel = CancellationToken::new();
    for (input, expected) in [
        ("今天想喝点茉莉花茶", "主人喜欢喝茉莉花茶"),
        (
            "what is Emma up to?",
            "Emma, the owner's sister, lives in Boston",
        ),
    ] {
        let recall = memories.recall(input, &cancel).await.unwrap();
        assert!(recall.keywords_only.is_some());
        assert_eq!(
            texts(&recall.memories)[..2],
            [expected, "项目 29 的会议安排在星期二"]
        );
    }
}

/// An embedding service that fails once it has answered as many requests as are left.
struct MeteredEmbedding {
    left: AtomicUsize,
}

#[async_trait]
impl Embedding for MeteredEmbedding {
    async fn embed(
        &self,
        _: &ProviderSettings,
        inputs: Vec<String>,
    ) -> Result<Vec<Vec<f32>>, Failure> {
        let left = |left: usize| left.checked_sub(1);
        match self
            .left
            .try_update(Ordering::SeqCst, Ordering::SeqCst, left)
        {
            Ok(_) => Ok(vectors(&inputs, 64)),
            Err(_) => Err(Failure {
                code: code::PROVIDER_NETWORK.into(),
                message: "no request is left".into(),
                retryable: true,
            }),
        }
    }
}

/// Memories may arrive in numbers from another node. One recall embeds all of them, however many
/// requests that takes; when the service fails halfway, the next goes on from there.
#[tokio::test]
async fn a_recall_embeds_every_memory_that_has_no_vector() {
    let dir = tempfile::tempdir().unwrap();
    let provider = Arc::new(MeteredEmbedding {
        left: AtomicUsize::new(1),
    });
    let (memories, _) = open(dir.path(), provider.clone()).await;
    for i in 0..130 {
        save(&memories, &format!("项目 {i} 的会议安排在星期二"), false).await;
    }
    let cancel = CancellationToken::new();
    let recall = memories.recall("会议", &cancel).await.unwrap();
    assert!(recall.keywords_only.is_some());
    let unindexed = memories.list().await.unwrap().unindexed.len();
    assert!((1..130).contains(&unindexed), "{unindexed}");
    provider.left.store(100, Ordering::SeqCst);
    let recall = memories.recall("会议", &cancel).await.unwrap();
    assert!(recall.keywords_only.is_none());
    assert!(memories.list().await.unwrap().unindexed.is_empty());
}

/// The Agent gets no more memories than it asked for, though some have a vector and some do not.
#[tokio::test]
async fn a_search_returns_at_most_what_was_asked_for() {
    let dir = tempfile::tempdir().unwrap();
    let provider = ScriptedProvider::new(vec![]);
    let (memories, _) = open(dir.path(), provider.clone()).await;
    save(&memories, "Owner likes tea", false).await;
    let cancel = CancellationToken::new();
    memories.recall("tea", &cancel).await.unwrap();
    *provider.embedding_failure.lock().unwrap() = Some(Failure {
        code: code::PROVIDER_NETWORK.into(),
        message: "embedding service unavailable".into(),
        retryable: true,
    });
    save(&memories, "Owner's sister grows green tea", false).await;
    let arguments = serde_json::json!({ "query": "green tea", "limit": 1 });
    let found = answer(&memories, "memory_search", CallId::new(), &arguments).await;
    let Outcome::Ok { value, .. } = found else {
        panic!("{found:?}")
    };
    let found = value["memories"].as_array().unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0]["text"], "Owner's sister grows green tea");
}

/// The tool named `name` that acts on `memories`.
fn tool(memories: &Arc<Memories>, name: &str) -> Arc<dyn Tool> {
    let mut tools = memory_tools(memories.clone()).unwrap().into_iter();
    tools.find(|tool| tool.spec().name == name).unwrap()
}

/// What the tool named `name` answers to `arguments`, given as the call `call`.
async fn answer(
    memories: &Arc<Memories>,
    name: &str,
    call: CallId,
    arguments: &serde_json::Value,
) -> Outcome {
    let session = SessionRef {
        id: SessionId::new(),
        name: "main".parse().unwrap(),
    };
    let context = CallContext {
        session,
        node: None,
        working_dir: WorkingDir::new(NodeId::new(), "/work".into()).unwrap(),
        environment: Arc::new(Environment::default()),
        call,
        cancel: CancellationToken::new(),
        result_budget: 16 * 1024,
    };
    let arguments = arguments.as_object().unwrap().clone();
    tool(memories, name).call(context, arguments).await
}

/// A call cut off before its result was recorded is settled with the answer it would have had,
/// and changes nothing again; one that never reached the control plane is unknown.
#[tokio::test]
async fn an_interrupted_change_is_told_as_it_was_decided() {
    let dir = tempfile::tempdir().unwrap();
    let (memories, _) = open(dir.path(), ScriptedProvider::new(vec![])).await;
    let known = save(&memories, "Owner likes coffee", false).await;
    let changes = [
        (
            "memory_save",
            serde_json::json!({ "text": "Owner has a cat" }),
        ),
        (
            "memory_update",
            serde_json::json!({ "id": known, "text": "Owner likes tea" }),
        ),
        ("memory_forget", serde_json::json!({ "id": known })),
        (
            "memory_update",
            serde_json::json!({ "id": known, "pinned": true }),
        ),
        ("memory_forget", serde_json::json!({ "id": known })),
    ];
    for (name, arguments) in &changes {
        let interrupted = async |call| {
            let arguments = arguments.as_object().unwrap().clone();
            let tool = tool(&memories, name);
            tool.interrupted_call(call, arguments).await.unwrap()
        };
        let call = CallId::new();
        assert!(matches!(interrupted(call).await, Outcome::Unknown { .. }));
        let answered = answer(&memories, name, call, arguments).await;
        assert!(!matches!(answered, Outcome::Unknown { .. }));
        assert_eq!(interrupted(call).await, answered, "{name}");
    }
    let listed = memories.list().await.unwrap().memories;
    assert_eq!(texts(&listed), ["Owner has a cat"]);
}

/// A change that the control plane may have taken is unknown, and one it did not take failed: the
/// Agent may make the second again. The memories there are stay within reach all the while.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_change_without_an_answer_is_unknown_and_one_not_taken_failed() {
    let dir = tempfile::tempdir().unwrap();
    let (memories, _store) = open(dir.path(), ScriptedProvider::new(vec![])).await;
    save(&memories, "Owner likes tea", true).await;
    let database = rusqlite::Connection::open(dir.path().join("enco.db")).unwrap();
    let refuse =
        "CREATE TRIGGER refuse BEFORE INSERT ON memories BEGIN SELECT RAISE(FAIL, 'refused'); END";
    database.execute_batch(refuse).unwrap();
    let arguments = serde_json::json!({ "text": "Owner has a cat" });
    let save = async || answer(&memories, "memory_save", CallId::new(), &arguments).await;
    // The control plane takes the command, and stops as it fails to write the memory.
    assert!(matches!(save().await, Outcome::Unknown { .. }));
    assert!(matches!(save().await, Outcome::Failed { .. }));
    let recalled = memories.recall("tea", &CancellationToken::new()).await;
    assert_eq!(texts(&recalled.unwrap().memories), ["Owner likes tea"]);
    assert_eq!(
        texts(&memories.pinned().await.unwrap()),
        ["Owner likes tea"]
    );
}

/// What is saved, corrected or forgotten on one node is so on the other as well, whichever node
/// it is done on. A node out of reach of the other recalls what it knows, and saves nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_memory_is_the_same_on_every_node() {
    let (mesh, first, second) =
        space::two_nodes(ScriptedProvider::new(vec![]), ScriptedProvider::new(vec![])).await;
    let memories = async |node: &space::Node| {
        let registry = node.kernel.registry().clone();
        open_memories(node.root(), node.store.clone(), registry).await
    };
    let (here, there) = (memories(&first).await, memories(&second).await);
    let recalled = async |memories: &Memories| {
        let recall = memories.recall("tea", &CancellationToken::new()).await;
        let recall = recall.unwrap();
        assert!(recall.keywords_only.is_none());
        assert!(memories.list().await.unwrap().unindexed.is_empty());
        let found = recall.memories.into_iter();
        found
            .map(|memory| memory.text.to_string())
            .collect::<Vec<_>>()
    };

    let tea = save(&there, "Owner likes green tea", false).await;
    assert_eq!(recalled(&there).await, ["Owner likes green tea"]);
    first.follows(&second).await;
    assert_eq!(recalled(&here).await, ["Owner likes green tea"]);

    correct(&here, tea, "Owner likes black tea").await;
    second.follows(&first).await;
    assert_eq!(recalled(&there).await, ["Owner likes black tea"]);

    space::part(&mesh, &first, &second);
    let text = "Owner has a cat".parse().unwrap();
    let refused = there.save(CommandId::new(), text, false).await;
    assert!(!refused.unwrap_err().decision_unknown());
    assert_eq!(recalled(&there).await, ["Owner likes black tea"]);
    assert!(here.forget(CommandId::new(), tea).await.unwrap());
    space::mend(&mesh, &first, &second);
    second.follows(&first).await;
    assert_eq!(recalled(&there).await, Vec::<String>::new());
    first.stop().await;
    second.stop().await;
}

/// An embedding service that, once blocked, answers a request only when it is released.
#[derive(Default)]
struct GatedEmbedding {
    blocked: AtomicBool,
    entered: Notify,
    released: Notify,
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
            self.released.notified().await;
        }
        Ok(vectors(&inputs, 64))
    }
}

/// What changes while the service embeds a message is offered as it is afterwards, all of it: no
/// memory as it was before, and none left out because it was pinned meanwhile.
#[tokio::test]
async fn a_round_is_offered_the_memories_of_one_moment() {
    let dir = tempfile::tempdir().unwrap();
    let provider = Arc::new(GatedEmbedding::default());
    let (memories, store) = open(dir.path(), provider.clone()).await;
    let home = save(&memories, "Owner lives in Rome", true).await;
    let station = save(&memories, "Owner's station is Roma Termini", false).await;
    let session = root_named(&store, "main").await;
    let message = Event {
        id: EventId::new(),
        session: session.id,
        source: EventSource::Cli,
        body: EventBody::UserMessage {
            text: "Which train does the owner take home?".into(),
            attachments: vec![],
            unviewable: vec![],
            earlier: vec![],
            quote: None,
        },
        received_at: chrono::Utc::now(),
    };
    let query = ContextQuery {
        session,
        latest_event: Some(message),
        new_input: true,
        cancel: CancellationToken::new(),
    };
    provider.blocked.store(true, Ordering::SeqCst);
    let source = MemoryContextSource::new(memories.clone());
    let offered = tokio::spawn(async move { source.contribute(&query).await });
    tokio::time::timeout(Duration::from_secs(10), provider.entered.notified())
        .await
        .unwrap();
    for (id, text, pinned) in [
        (home, "Owner lives in Paris", false),
        (station, "Owner's station is Saint-Lazare", true),
    ] {
        let text = Some(text.parse().unwrap());
        let corrected = memories.update(CommandId::new(), id, text, Some(pinned));
        assert!(corrected.await.unwrap());
    }
    provider.released.notify_one();
    let offered = offered.await.unwrap().unwrap().memories;
    assert_eq!(
        texts(&offered),
        ["Owner's station is Saint-Lazare", "Owner lives in Paris"]
    );
}

#[tokio::test]
async fn cancellation_needs_no_dirty_state_and_writes_do_not_wait_for_embedding() {
    let dir = tempfile::tempdir().unwrap();
    let provider = Arc::new(GatedEmbedding::default());
    let (memories, _) = open(dir.path(), provider.clone()).await;
    let memory = save(&memories, "old statement", false).await;
    provider.blocked.store(true, Ordering::SeqCst);
    let cancel = CancellationToken::new();
    let token = cancel.clone();
    let actor = memories.clone();
    let recall = tokio::spawn(async move { actor.recall("statement", &token).await });
    tokio::time::timeout(Duration::from_secs(10), provider.entered.notified())
        .await
        .unwrap();
    tokio::time::timeout(
        Duration::from_secs(10),
        correct(&memories, memory, "corrected statement"),
    )
    .await
    .unwrap();
    cancel.cancel();
    assert!(matches!(recall.await.unwrap(), Err(MemoryError::Cancelled)));
    provider.blocked.store(false, Ordering::SeqCst);
    let result = memories
        .recall("corrected statement", &CancellationToken::new())
        .await
        .unwrap();
    assert!(texts(&result.memories).contains(&"corrected statement"));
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
    let memories = open_memories(dir.path(), store.clone(), registry.clone()).await;
    let memory = save(&memories, "Owner likes tea", false).await;
    let cancel = CancellationToken::new();
    memories.recall("tea", &cancel).await.unwrap();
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
        let recalled = memories.recall("tea", &cancel).await.unwrap();
        assert!(recalled.keywords_only.is_some(), "{field}");
        let unindexed = memories.list().await.unwrap().unindexed;
        assert_eq!(unindexed, [memory], "{field}");
        let identity: serde_json::Value = serde_json::from_slice(
            &std::fs::read(dir.path().join("memory-index/index.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(identity[field], value);
        *provider.embedding_failure.lock().unwrap() = None;
        memories.recall("tea", &cancel).await.unwrap();
        assert!(memories.list().await.unwrap().unindexed.is_empty());
    }

    document["endpoint"]["embed"]["secret"] = FIXTURE_SECRET.into();
    let request = configuration_request(&store, document.clone()).await;
    submit(&registry, request).await.unwrap();
    *provider.embedding_failure.lock().unwrap() = Some(offline);
    memories.recall("tea", &cancel).await.unwrap();
    assert!(memories.list().await.unwrap().unindexed.is_empty());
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
    let memories = open_memories(dir.path(), store.clone(), registry.clone()).await;
    let recalled = memories.recall("tea", &cancel).await.unwrap();
    assert_eq!(recalled.keywords_only.unwrap().code, code::CONFIG_INVALID);
    assert_eq!(recalled.memories[0].id, memory);
    *provider.embedding_failure.lock().unwrap() = None;
    submit(&registry, configuration_request(&store, document).await)
        .await
        .unwrap();
    memories.recall("tea", &cancel).await.unwrap();
    assert!(memories.list().await.unwrap().unindexed.is_empty());
    assert!(registry.status().await.unwrap().config.invalid.is_empty());
}

/// Register through the previous host, whose memory table did not declare an endpoint use.
async fn register_previous_host_config(
    store: Arc<FullNodeStore>,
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
