//! Recalling: every memory is ranked for a query, by meaning and keywords together, or by keywords
//! alone while the embedding service is unavailable.
use super::{
    Memories, MemoryError, check_cancel, index::MemoryIndex, keywords::by_keywords, reported_call,
    settings::EmbeddingEndpoint,
};
use crate::limits::EMBED_BATCH;
use enco_core::*;
use enco_kernel::View;
use std::{cmp::Reverse, collections::HashMap, iter};
use tokio::sync::OwnedMutexGuard;
use tokio_util::sync::CancellationToken;

/// Every memory, ranked for a query.
pub struct Recall {
    /// Every memory as the store holds it now, the closest to the query first.
    pub memories: Vec<Memory>,
    /// Why keywords alone ranked them, when they did; callers must say so.
    pub keywords_only: Option<Failure>,
}

impl Recall {
    /// What tells the model that keywords alone ranked the memories, and why; none when meaning
    /// counted too.
    pub(super) fn keywords_only_notice(&self) -> Option<String> {
        self.keywords_only.as_ref().map(|failure| {
            format!(
                "could not search by meaning ({}): {}; the memories were ranked by keywords only",
                failure.code, failure.message
            )
        })
    }
}

/// Why the index was not searched.
enum SearchError {
    /// The embedding service, or the settings that name it, failed: keywords rank the memories.
    Embedding(Failure),
    /// The recall fails with it.
    Memory(MemoryError),
}

impl From<Failure> for SearchError {
    fn from(failure: Failure) -> Self {
        Self::Embedding(failure)
    }
}

impl From<MemoryError> for SearchError {
    fn from(error: MemoryError) -> Self {
        Self::Memory(error)
    }
}

type IndexGuard = OwnedMutexGuard<MemoryIndex>;

impl Memories {
    /// Rank every memory for `query`, the closest first; those that do not match it follow, the
    /// latest changed first.
    ///
    /// Meaning and keywords rank them together. That takes a vector for each memory, so those that
    /// have none are embedded first; when the embedding service cannot, keywords alone rank all of
    /// them.
    pub async fn recall(
        &self,
        query: &str,
        cancel: &CancellationToken,
    ) -> Result<Recall, MemoryError> {
        let found = self.search_index(query, cancel).await;
        // The index only nominates: what the memories say, which are pinned and which there still
        // are, the store tells in one read. One saved since the search follows those it found.
        let mut memories = self.store.memories().await?;
        check_cancel(cancel)?;
        memories.sort_by_key(|memory| Reverse(memory.updated_at));
        match found {
            Ok(found) => Ok(Recall {
                memories: in_order_of(&found, memories),
                keywords_only: None,
            }),
            Err(SearchError::Embedding(failure)) => Ok(Recall {
                memories: by_keywords(query, memories),
                keywords_only: Some(failure),
            }),
            Err(SearchError::Memory(error)) => Err(error),
        }
    }

    /// The memories that the index finds for `query`, the closest first, once it covers all of
    /// them.
    async fn search_index(
        &self,
        query: &str,
        cancel: &CancellationToken,
    ) -> Result<Vec<MemoryId>, SearchError> {
        let index = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(MemoryError::Cancelled.into()),
            index = self.index.clone().lock_owned() => index,
        };
        let view = self.registry.view();
        let settings = self.settings.get(&view).map_err(config_failure)?;
        let endpoint = &settings.embedding;
        let (index, unindexed) = self.reconcile_index(index, endpoint).await?;
        check_cancel(cancel)?;

        let texts = unindexed.iter().map(|memory| memory.text.to_string());
        let texts: Vec<_> = iter::once(query.to_owned()).chain(texts).collect();
        let (vectors, embedded) = self.embed(&texts, &view, endpoint, cancel).await;
        let mut vectors = vectors.into_iter();
        // Empty only when nothing was embedded, and then `embedded` says why.
        let query_vector = vectors.next().unwrap_or_default();
        // What was embedded stays in the index, also when the rest could not be.
        let vectors = unindexed.into_iter().zip(vectors);
        let (index, ()) = use_index(index, |index| index.add(vectors)).await?;
        embedded?;

        let query = query.to_owned();
        let search = move |index: &mut MemoryIndex| index.search(&query, &query_vector);
        let (_, found) = use_index(index, search).await?;
        check_cancel(cancel)?;
        Ok(found)
    }

    /// Bring the index in step with the store, for the vector space of `endpoint`; the memories it
    /// has no vector of.
    pub(super) async fn reconcile_index(
        &self,
        index: IndexGuard,
        endpoint: &EmbeddingEndpoint,
    ) -> Result<(IndexGuard, Vec<Memory>), MemoryError> {
        let memories = self.store.memories().await?;
        let endpoint = endpoint.clone();
        use_index(index, move |index| index.reconcile(&endpoint, memories)).await
    }

    /// Embed `texts` in as many requests as that takes: their vectors in order, as far as it got,
    /// and whether it got to the end.
    async fn embed(
        &self,
        texts: &[String],
        view: &View,
        endpoint: &EmbeddingEndpoint,
        cancel: &CancellationToken,
    ) -> (Vec<Vec<f32>>, Result<(), SearchError>) {
        let mut vectors = Vec::with_capacity(texts.len());
        for batch in texts.chunks(EMBED_BATCH) {
            match self
                .embed_batch(batch.to_vec(), view, endpoint, cancel)
                .await
            {
                Ok(batch) => vectors.extend(batch),
                Err(error) => return (vectors, Err(error)),
            }
        }
        (vectors, Ok(()))
    }

    /// The vector of each of `texts`, in their order, as wide as `endpoint` declares.
    async fn embed_batch(
        &self,
        texts: Vec<String>,
        view: &View,
        endpoint: &EmbeddingEndpoint,
        cancel: &CancellationToken,
    ) -> Result<Vec<Vec<f32>>, SearchError> {
        let EmbeddingEndpoint {
            endpoint,
            dimensions,
        } = endpoint;
        let vectors = reported_call(
            &self.registry,
            view.exports.embedding(endpoint),
            cancel,
            |adapter| async move { adapter.embed(&endpoint.settings, texts).await },
        )
        .await??;
        if vectors
            .iter()
            .any(|vector| vector.len() != dimensions.get())
        {
            return Err(SearchError::Embedding(Failure {
                code: code::PROVIDER_BAD_RESPONSE.into(),
                message: "embedding dimensions do not match the index configuration".into(),
                retryable: false,
            }));
        }
        Ok(vectors)
    }
}

/// `memories` in the order of `found`; those not in it follow in the order given.
fn in_order_of(found: &[MemoryId], mut memories: Vec<Memory>) -> Vec<Memory> {
    let places: HashMap<_, _> = found.iter().zip(0..).collect();
    // The sort is stable, so the others keep the order given.
    memories.sort_by_key(|memory| places.get(&memory.id).copied().unwrap_or(usize::MAX));
    memories
}

/// Use the index off the async threads.
///
/// The guard goes along and comes back, so one recall reconciles and searches it in one turn. The
/// caller waits for the work also when it is cancelled, so no write outlives its turn.
async fn use_index<T: Send + 'static>(
    mut index: IndexGuard,
    work: impl FnOnce(&mut MemoryIndex) -> Result<T, MemoryError> + Send + 'static,
) -> Result<(IndexGuard, T), MemoryError> {
    tokio::task::spawn_blocking(move || {
        let value = work(&mut index)?;
        Ok((index, value))
    })
    .await
    .map_err(|error| MemoryError::Index(error.to_string()))?
}

fn config_failure(error: enco_kernel::SettingsError) -> Failure {
    Failure {
        code: code::CONFIG_INVALID.into(),
        message: error.to_string(),
        retryable: false,
    }
}
