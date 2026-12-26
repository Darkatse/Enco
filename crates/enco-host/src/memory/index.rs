//! The index over the memories, which finds them by meaning and keywords. It is kept in step with
//! the store by revision, and can always be rebuilt from it.
use super::{MemoryError, settings::EmbeddingEndpoint};
use enco_core::{Memory, MemoryId};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};
use triviumdb::{Database, SearchConfig, TriviumError, database::Config};

/// The index kept in the directory `path`, closed until [`Self::reconcile`] opens it.
pub(super) struct MemoryIndex {
    path: PathBuf,
    open: Option<OpenIndex>,
}

/// An index open for one vector space.
struct OpenIndex {
    /// The vector space, which [`EmbeddingEndpoint::identity`] tells.
    identity: serde_json::Value,
    db: Database<f32>,
    /// The memories the index covers.
    entries: HashMap<MemoryId, Entry>,
}

/// The vector and the words of one memory.
#[derive(Clone, Copy)]
struct Entry {
    /// Where Trivium keeps them.
    node: u64,
    /// The revision of the memory they are of.
    rev: u64,
}

/// What Trivium keeps with a vector: the memory it is of.
#[derive(Serialize, Deserialize)]
struct Payload {
    memory: MemoryId,
    rev: u64,
}

impl MemoryIndex {
    pub fn new(path: PathBuf) -> Self {
        Self { path, open: None }
    }

    /// Bring the index in step with `memories` for the vector space of `endpoint`; those of them it
    /// does not cover then.
    ///
    /// It drops what changed or is forgotten, and starts empty when the vector space is another.
    pub fn reconcile(
        &mut self,
        endpoint: &EmbeddingEndpoint,
        mut memories: Vec<Memory>,
    ) -> Result<Vec<Memory>, MemoryError> {
        let identity = endpoint.identity();
        let open = self.open.as_ref();
        if open.is_some_and(|open| open.identity == identity) {
            self.while_open(|open| open.drop_stale(&memories))?;
        } else {
            // Release Trivium's file lock before opening the next vector space.
            self.open = None;
            self.open = Some(OpenIndex::open(&self.path, endpoint, &memories)?);
        }
        memories.retain(|memory| !self.covers(memory));
        Ok(memories)
    }

    /// Whether the index holds `memory` as it is now.
    pub fn covers(&self, memory: &Memory) -> bool {
        let entries = self.open.as_ref().map(|open| &open.entries);
        let entry = entries.and_then(|entries| entries.get(&memory.id));
        entry.is_some_and(|entry| entry.rev == memory.rev)
    }

    /// Cover each of `memories`, which the index does not yet, with its vector.
    pub fn add(
        &mut self,
        memories: impl Iterator<Item = (Memory, Vec<f32>)>,
    ) -> Result<(), MemoryError> {
        self.while_open(|open| open.add(memories))
    }

    /// The memories closest to `query`, whose vector is `vector`, by meaning and keywords together;
    /// the closest first.
    ///
    /// Those that share no word with it and whose meaning points the other way are left out.
    pub fn search(&mut self, query: &str, vector: &[f32]) -> Result<Vec<MemoryId>, MemoryError> {
        self.while_open(|open| open.search(query, vector))
    }

    /// Use the index, which [`Self::reconcile`] opened; a failure closes it, and the next one opens
    /// it again.
    ///
    /// A failed write may leave the entries behind the file, and opening it reads them anew.
    fn while_open<T>(
        &mut self,
        work: impl FnOnce(&mut OpenIndex) -> Result<T, MemoryError>,
    ) -> Result<T, MemoryError> {
        let open = self
            .open
            .as_mut()
            .ok_or_else(|| error("the index is not open"))?;
        work(open).inspect_err(|_| self.open = None)
    }
}

impl OpenIndex {
    /// Open the index in the directory `path` and drop what is out of step with `memories`.
    fn open(
        path: &Path,
        endpoint: &EmbeddingEndpoint,
        memories: &[Memory],
    ) -> Result<Self, MemoryError> {
        let identity = endpoint.identity();
        let previous = std::fs::read(path.join("index.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok());
        if previous.as_ref() != Some(&identity) {
            reset(path, &identity)?;
        }
        let file = path.join("memory.tdb");
        let file = file
            .to_str()
            .ok_or_else(|| error("index path is not UTF-8"))?;
        let config = Config {
            dim: endpoint.dimensions.get(),
            load_text_index: false,
            ..Default::default()
        };
        let mut db = match Database::<f32>::open_with_config(file, config) {
            Ok(db) => db,
            Err(e @ TriviumError::DatabaseLocked(_)) => return Err(error(e)),
            Err(_) => {
                reset(path, &identity)?;
                Database::open_with_config(file, config).map_err(error)?
            }
        };
        let payload = |node| serde_json::from_value(db.get_payload(node)?).ok();
        let nodes = db.get_all_ids().into_iter();
        let Compared { current, stale } =
            compare(memories, nodes.map(|node| (node, payload(node))));
        delete(&mut db, &stale)?;
        // Trivium persists vectors in its WAL, but its text index must be rebuilt.
        for memory in memories {
            if let Some(entry) = current.get(&memory.id) {
                db.index_text(entry.node, memory.text.as_str())
                    .map_err(error)?;
            }
        }
        db.build_text_index().map_err(error)?;
        db.flush().map_err(error)?;
        Ok(Self {
            identity,
            db,
            entries: current,
        })
    }

    /// Drop what is out of step with `memories`.
    fn drop_stale(&mut self, memories: &[Memory]) -> Result<(), MemoryError> {
        let nodes = self.entries.iter().map(|(&memory, entry)| {
            let rev = entry.rev;
            (entry.node, Some(Payload { memory, rev }))
        });
        let Compared { current, stale } = compare(memories, nodes);
        delete(&mut self.db, &stale)?;
        self.entries = current;
        Ok(())
    }

    fn add(
        &mut self,
        memories: impl Iterator<Item = (Memory, Vec<f32>)>,
    ) -> Result<(), MemoryError> {
        for (Memory { id, text, rev, .. }, vector) in memories {
            let payload = serde_json::to_value(Payload { memory: id, rev }).map_err(error)?;
            let node = self.db.insert(&vector, payload).map_err(error)?;
            self.db.index_text(node, text.as_str()).map_err(error)?;
            self.entries.insert(id, Entry { node, rev });
        }
        self.db.build_text_index().map_err(error)
    }

    fn search(&self, query: &str, vector: &[f32]) -> Result<Vec<MemoryId>, MemoryError> {
        let config = SearchConfig {
            top_k: self.entries.len(),
            expand_depth: 0,
            min_score: 0.,
            enable_text_hybrid_search: true,
            ..Default::default()
        };
        let hits = self.db.search_hybrid(Some(query), Some(vector), &config);
        let memory = |payload| {
            let payload: Payload = serde_json::from_value(payload).map_err(error)?;
            Ok(payload.memory)
        };
        let hits = hits.map_err(error)?.into_iter();
        hits.map(|hit| memory(hit.payload)).collect()
    }
}

/// The nodes of an index, compared with the memories there are.
struct Compared {
    /// Each memory that exactly one node holds as it is now, with that node.
    current: HashMap<MemoryId, Entry>,
    /// The other nodes.
    stale: Vec<u64>,
}

fn compare(
    memories: &[Memory],
    nodes: impl IntoIterator<Item = (u64, Option<Payload>)>,
) -> Compared {
    let revisions: HashMap<_, _> = memories.iter().map(|m| (m.id, m.rev)).collect();
    let nodes: Vec<_> = nodes.into_iter().collect();
    let mut counts = HashMap::new();
    for payload in nodes.iter().filter_map(|(_, payload)| payload.as_ref()) {
        *counts.entry(payload.memory).or_insert(0) += 1;
    }
    let mut current = HashMap::new();
    let mut stale = vec![];
    for (node, payload) in nodes {
        match payload {
            Some(Payload { memory, rev })
                if revisions.get(&memory) == Some(&rev) && counts.get(&memory) == Some(&1) =>
            {
                current.insert(memory, Entry { node, rev });
            }
            _ => stale.push(node),
        }
    }
    Compared { current, stale }
}

fn delete(db: &mut Database<f32>, nodes: &[u64]) -> Result<(), MemoryError> {
    if !nodes.is_empty() {
        db.delete_many_atomic(nodes).map_err(error)?;
    }
    Ok(())
}

fn reset(path: &Path, identity: &serde_json::Value) -> Result<(), MemoryError> {
    if path.exists() {
        std::fs::remove_dir_all(path).map_err(error)?;
    }
    std::fs::create_dir_all(path).map_err(error)?;
    std::fs::write(
        path.join("index.json"),
        serde_json::to_vec(identity).map_err(error)?,
    )
    .map_err(error)
}

fn error(error: impl std::fmt::Display) -> MemoryError {
    MemoryError::Index(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The memory `id` at its revision `rev`.
    fn memory(id: MemoryId, rev: u64) -> Memory {
        let at = enco_core::DateTime::UNIX_EPOCH;
        Memory {
            id,
            text: "Owner likes tea".parse().unwrap(),
            pinned: false,
            created_at: at,
            updated_at: at,
            rev,
        }
    }

    #[test]
    fn reconciliation_rejects_duplicate_invalid_and_stale_nodes() {
        let duplicate = MemoryId::new();
        let stale = MemoryId::new();
        let current = MemoryId::new();
        let memories = [memory(duplicate, 2), memory(stale, 3), memory(current, 4)];
        let compared = compare(
            &memories,
            [
                (
                    10,
                    Some(Payload {
                        memory: duplicate,
                        rev: 2,
                    }),
                ),
                (
                    11,
                    Some(Payload {
                        memory: duplicate,
                        rev: 2,
                    }),
                ),
                (12, None),
                (
                    13,
                    Some(Payload {
                        memory: stale,
                        rev: 2,
                    }),
                ),
                (
                    14,
                    Some(Payload {
                        memory: current,
                        rev: 4,
                    }),
                ),
            ],
        );
        assert_eq!(compared.stale, [10, 11, 12, 13]);
        assert_eq!(compared.current.len(), 1);
        assert_eq!(compared.current[&current].node, 14);
        assert_eq!(compared.current[&current].rev, 4);
    }
}
