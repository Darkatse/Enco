//! The owner's memories: the control plane decides them, the store holds them, and a derived index
//! finds them.
//!
//! The index never owns memory content, so deleting it loses nothing; it is rebuilt from the store.
mod context;
mod index;
mod keywords;
mod recall;
mod relevance;
mod settings;
mod tools;

use crate::store::FullNodeStore;
pub use context::MemoryContextSource;
use enco_core::*;
use enco_kernel::{Clock, Export, Registry, RegistryError, StoreError, SubmitError, Verdict};
use index::MemoryIndex;
pub use recall::Recall;
use settings::SettingsCache;
pub use settings::TABLE_OWNER;
use std::{cmp::Reverse, path::PathBuf, sync::Arc};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;
pub use tools::{memory_tool_specs, memory_tools};

/// Every memory, and which of them this node's index does not cover yet.
#[derive(serde::Serialize, serde::Deserialize)]
pub struct MemoryList {
    /// Every memory, the pinned ones first and the latest changed leading.
    pub memories: Vec<Memory>,
    /// The memories the index does not cover yet.
    pub unindexed: Vec<MemoryId>,
}

/// Why the memories could not be listed or recalled.
#[derive(Debug, thiserror::Error)]
pub enum MemoryError {
    /// The registry failed while the embedding plugin's result was reported to it.
    #[error(transparent)]
    Registry(#[from] RegistryError),
    /// The store could not read them.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The index cannot be read or written; deleting it while Enco is stopped rebuilds it.
    #[error("memory index: {0}; stop Enco and delete memory-index to rebuild it")]
    Index(String),
    /// The caller cancelled the operation.
    #[error("cancelled")]
    Cancelled,
}

/// The owner's memories on this node: what changes them and what recalls them.
pub struct Memories {
    store: Arc<FullNodeStore>,
    index: Arc<Mutex<MemoryIndex>>,
    settings: SettingsCache,
    registry: Arc<Registry>,
    clock: Arc<dyn Clock>,
}

impl Memories {
    /// The memories in `store`, with the index in the directory `index_path` in step with them.
    ///
    /// Those the index does not cover are embedded when something is recalled.
    pub async fn open(
        store: Arc<FullNodeStore>,
        registry: Arc<Registry>,
        clock: Arc<dyn Clock>,
        index_path: PathBuf,
    ) -> Result<Arc<Self>, MemoryError> {
        let memories = Arc::new(Self {
            store,
            index: Arc::new(Mutex::new(MemoryIndex::new(index_path))),
            settings: SettingsCache::default(),
            registry,
            clock,
        });

        // Settings that cannot be read leave the index closed, and each recall says why.
        let view = memories.registry.view();
        if let Ok(settings) = memories.settings.get(&view) {
            let index = memories.index.clone().lock_owned().await;
            let endpoint = &settings.embedding;
            memories.reconcile_index(index, endpoint).await?;
        }
        Ok(memories)
    }

    /// Save a memory that says `text`, as the command `command`; the identity it has.
    ///
    /// The command is derived from what asks for the change, so a request made again is decided
    /// once. This node holds the change when it returns, and the other nodes do as they hear of it.
    pub async fn save(
        &self,
        command: CommandId,
        text: Statement,
        pinned: bool,
    ) -> Result<MemoryId, SubmitError> {
        let at = self.clock.now();
        self.store.save_memory(command, text, pinned, at).await
    }

    /// Correct the memory `id`, as the command `command`, in what is given; whether there is such a
    /// memory.
    pub async fn update(
        &self,
        command: CommandId,
        id: MemoryId,
        text: Option<Statement>,
        pinned: Option<bool>,
    ) -> Result<bool, SubmitError> {
        let at = self.clock.now();
        let store = &self.store;
        store.update_memory(command, id, text, pinned, at).await
    }

    /// Forget the memory `id`, as the command `command`; whether there was such a memory.
    pub async fn forget(&self, command: CommandId, id: MemoryId) -> Result<bool, SubmitError> {
        self.store.forget_memory(command, id).await
    }

    /// Every pinned memory, in identity order: the same order on every node, whichever node it was
    /// pinned on.
    pub async fn pinned(&self) -> Result<Vec<Memory>, MemoryError> {
        Ok(self.store.pinned_memories().await?)
    }

    /// Every memory and what the index lacks of them, without contacting the embedding service.
    pub async fn list(&self) -> Result<MemoryList, MemoryError> {
        let index = self.index.lock().await;
        let mut memories = self.store.memories().await?;
        memories.sort_by_key(|memory| Reverse((memory.pinned, memory.updated_at)));
        let unindexed = memories.iter().filter(|memory| !index.covers(memory));
        let unindexed = unindexed.map(|memory| memory.id).collect();
        Ok(MemoryList {
            memories,
            unindexed,
        })
    }
}

/// Invoke one resolved export until cancelled and report its verdict before returning the result.
///
/// An export that cannot be resolved is an ordinary failure with no code to report.
async fn reported_call<T: ?Sized, R, F>(
    registry: &Registry,
    export: Result<Export<T>, Failure>,
    cancel: &CancellationToken,
    call: impl FnOnce(Arc<T>) -> F,
) -> Result<Result<R, Failure>, MemoryError>
where
    F: Future<Output = Result<R, Failure>>,
{
    let result = match export {
        Ok(Export { code, adapter, .. }) => {
            let result = tokio::select! {
                biased;
                _ = cancel.cancelled() => Err(Failure {
                    code: code::CANCELLED.into(), message: "plugin call cancelled".into(), retryable: false,
                }),
                result = call(adapter) => result,
            };
            let verdict = match &result {
                Ok(_) => Verdict::Ok,
                Err(failure) => Verdict::Failed(failure.clone()),
            };
            registry.report(&code, verdict, None).await?;
            result
        }
        Err(failure) => Err(failure),
    };
    check_cancel(cancel)?;
    Ok(result)
}

fn check_cancel(cancel: &CancellationToken) -> Result<(), MemoryError> {
    if cancel.is_cancelled() {
        Err(MemoryError::Cancelled)
    } else {
        Ok(())
    }
}
