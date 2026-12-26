//! The Run a Session is in the middle of, read from the end of its Log and kept nowhere else.
use enco_core::*;

/// The Run that started and has not ended, at the end of a Log.
///
/// A Run's start, the inputs it took first and the start of its first Round are one commit, so it
/// has a Round.
#[derive(Debug)]
pub(crate) struct OpenRun<'a> {
    pub id: RunId,
    pub started_at: DateTime<Utc>,
    /// How many Rounds it has started.
    pub rounds: usize,
    pub latest_round: LatestRound<'a>,
    /// Its entries from its start, including those a compaction hides from the conversation.
    entries: &'a [Entry],
}

/// The latest Round of a Run.
#[derive(Debug)]
pub(crate) struct LatestRound<'a> {
    pub id: RoundId,
    pub safe_mode: bool,
    /// How it ended; none when it has not.
    pub end: Option<&'a RoundEnd>,
    /// Its entries between its start and its end.
    pub entries: &'a [Entry],
}

impl<'a> OpenRun<'a> {
    /// The Run at the end of `entries`, when it has not ended.
    pub fn find(entries: &'a [Entry]) -> Option<Self> {
        let start = latest_start_or_end(entries)?;
        let Entry {
            at,
            body: EntryBody::RunStarted { run },
            ..
        } = &entries[start]
        else {
            return None;
        };
        let entries = &entries[start..];
        let rounds = entries
            .iter()
            .filter(|entry| matches!(entry.body, EntryBody::RoundStarted { .. }));
        Some(Self {
            id: *run,
            started_at: *at,
            rounds: rounds.count(),
            latest_round: LatestRound::find(entries)?,
            entries,
        })
    }

    /// Its entries in the hold of the tree it goes on in now.
    ///
    /// What failed in an earlier one says nothing of this node: a model out of reach there may
    /// answer here.
    pub fn entries_here(&self) -> &'a [Entry] {
        let now = self.entries.last().map(|last| last.pos.epoch);
        let here = |entry: &Entry| Some(entry.pos.epoch) == now;
        let start = self.entries.partition_point(|entry| !here(entry));
        &self.entries[start..]
    }

    /// How far back `find` reads: to the latest start or end of a Run; `None` when no Run has
    /// started.
    pub fn reach(entries: &[Entry]) -> Option<LogPos> {
        latest_start_or_end(entries).map(|index| entries[index].pos)
    }
}

impl<'a> LatestRound<'a> {
    /// The latest Round among `run`, the entries of a Run.
    fn find(run: &'a [Entry]) -> Option<Self> {
        let (start, id, safe_mode) =
            run.iter()
                .enumerate()
                .rev()
                .find_map(|(index, entry)| match entry.body {
                    EntryBody::RoundStarted {
                        round, safe_mode, ..
                    } => Some((index, round, safe_mode)),
                    _ => None,
                })?;
        // What follows its end, such as a command consumed at the boundary, is not the Round's.
        let since = &run[start + 1..];
        let (entries, end) = since
            .iter()
            .enumerate()
            .find_map(|(index, entry)| match &entry.body {
                EntryBody::RoundEnded { end, .. } => Some((&since[..index], Some(end))),
                _ => None,
            })
            .unwrap_or((since, None));
        Some(Self {
            id,
            safe_mode,
            end,
            entries,
        })
    }
}

fn latest_start_or_end(entries: &[Entry]) -> Option<usize> {
    entries.iter().rposition(|entry| {
        matches!(
            entry.body,
            EntryBody::RunStarted { .. } | EntryBody::RunEnded { .. }
        )
    })
}
