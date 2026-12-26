//! Finding memories by the words they share with a query, which takes no vector.
use enco_core::Memory;
use triviumdb::{SearchConfig, index::text::TextIndex};

/// `memories` with the closest match to `query` first; those that share no word with it follow in
/// the order given.
pub(super) fn by_keywords(query: &str, memories: Vec<Memory>) -> Vec<Memory> {
    let mut words = TextIndex::new();
    for (place, memory) in (0..).zip(&memories) {
        words.add_text(place, memory.text.as_str());
    }
    words.build();
    // Scored as the index scores keywords.
    let SearchConfig {
        bm25_k1, bm25_b, ..
    } = SearchConfig::default();
    let scores = words.search_bm25(query, bm25_k1, bm25_b);
    let score = |place| scores.get(&place).copied().unwrap_or(0.0);
    let mut ranked: Vec<_> = (0..)
        .zip(memories)
        .map(|(place, memory)| (score(place), memory))
        .collect();
    // The sort is stable, so equal scores keep the order given.
    ranked.sort_by(|(one, _), (other, _)| other.total_cmp(one));
    ranked.into_iter().map(|(_, memory)| memory).collect()
}
