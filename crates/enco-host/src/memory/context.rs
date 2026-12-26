//! Memories in each Round's context: the pinned ones, and those recalled for a new message.
use super::{Memories, MemoryError};
use crate::limits::MEMORY_RECALL_DEFAULT;
use async_trait::async_trait;
use enco_core::*;
use enco_kernel::{ContextError, ContextQuery, ContextSource, OfferedMemories};
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

/// Offers the pinned memories, and the memories recalled for a new message, to each Round.
pub struct MemoryContextSource {
    memories: Arc<Memories>,
}

impl MemoryContextSource {
    /// Offer what `memories` holds.
    pub fn new(memories: Arc<Memories>) -> Self {
        Self { memories }
    }
}

#[async_trait]
impl ContextSource for MemoryContextSource {
    async fn contribute(&self, query: &ContextQuery) -> Result<OfferedMemories, ContextError> {
        let text = query
            .latest_event
            .as_ref()
            .filter(|_| query.new_input)
            .map(|event| event.canonical_message().joined_text())
            .filter(|text| !text.is_empty());
        let offered = match text {
            Some(text) => self.memories.offered_for(&text, &query.cancel).await,
            None => self
                .memories
                .pinned()
                .await
                .map(|memories| OfferedMemories {
                    memories,
                    omitted: vec![],
                }),
        };
        offered.map_err(|error| ContextError(error.to_string()))
    }
}

impl Memories {
    /// The pinned memories, then the closest to `text` among the others, without those judged
    /// unrelated to it.
    async fn offered_for(
        &self,
        text: &str,
        cancel: &CancellationToken,
    ) -> Result<OfferedMemories, MemoryError> {
        let recall = self.recall(text, cancel).await?;
        let notice = recall.keywords_only_notice().map(|reason| Omission {
            source: "memory:semantic".into(),
            reason,
        });
        let (mut memories, mut recalled): (Vec<_>, Vec<_>) = recall
            .memories
            .into_iter()
            .partition(|memory| memory.pinned);
        // As `Self::pinned` gives them, so the beginning of the request stays the same.
        memories.sort_by_key(|memory| memory.id);
        recalled.truncate(MEMORY_RECALL_DEFAULT as usize);
        let filtered = self.filter_relevance(text, recalled, cancel).await?;
        memories.extend(filtered.kept);
        Ok(OfferedMemories {
            memories,
            omitted: notice.into_iter().chain(filtered.omitted).collect(),
        })
    }
}
