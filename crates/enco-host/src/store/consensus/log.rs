//! The voter's log and vote, kept in the store's database.
use super::{Entry, LogId, Storage, TypeConfig, Vote, tables};
use crate::store::backend;
use openraft::{
    LogState, OptionalSend, RaftLogReader,
    storage::{IOFlushed, RaftLogStorage},
};
use rusqlite::TransactionBehavior;
use std::{fmt::Debug, io, ops::RangeBounds};

#[derive(Clone)]
pub(super) struct Log {
    storage: Storage,
}

impl Log {
    pub(super) fn new(storage: Storage) -> Self {
        Self { storage }
    }
}

impl RaftLogReader<TypeConfig> for Log {
    async fn try_get_log_entries<RB>(&mut self, range: RB) -> io::Result<Vec<Entry>>
    where
        RB: RangeBounds<u64> + Clone + Debug + OptionalSend,
    {
        let range = (range.start_bound().cloned(), range.end_bound().cloned());
        self.storage
            .run(move |connection| tables::entries(connection, range))
            .await
    }

    async fn read_vote(&mut self) -> io::Result<Option<Vote>> {
        self.storage
            .run(|connection| tables::vote(connection))
            .await
    }
}

impl RaftLogStorage<TypeConfig> for Log {
    type LogReader = Self;

    async fn get_log_state(&mut self) -> io::Result<LogState<TypeConfig>> {
        self.storage
            .run(|connection| {
                let tx = connection.transaction().map_err(backend)?;
                let last_purged_log_id = tables::purged(&tx)?;
                Ok(LogState {
                    last_log_id: tables::last(&tx)?.or_else(|| last_purged_log_id.clone()),
                    last_purged_log_id,
                })
            })
            .await
    }

    async fn get_log_reader(&mut self) -> Self {
        self.clone()
    }

    async fn save_vote(&mut self, vote: &Vote) -> io::Result<()> {
        let vote = vote.clone();
        self.storage
            .run(move |connection| tables::save_vote(connection, &vote))
            .await
    }

    async fn append<I>(&mut self, entries: I, callback: IOFlushed<TypeConfig>) -> io::Result<()>
    where
        I: IntoIterator<Item = Entry> + OptionalSend,
        I::IntoIter: OptionalSend,
    {
        let entries: Vec<_> = entries.into_iter().collect();
        self.storage
            .run(move |connection| {
                let tx = connection
                    .transaction_with_behavior(TransactionBehavior::Immediate)
                    .map_err(backend)?;
                tables::append(&tx, &entries)?;
                tx.commit().map_err(backend)
            })
            .await?;
        // The database syncs each commit to disk, so the entries are durable.
        callback.io_completed(Ok(()));
        Ok(())
    }

    async fn truncate_after(&mut self, last: Option<LogId>) -> io::Result<()> {
        self.storage
            .run(move |connection| tables::truncate_after(connection, last.as_ref()))
            .await
    }

    async fn purge(&mut self, upto: LogId) -> io::Result<()> {
        self.storage
            .run(move |connection| {
                let tx = connection
                    .transaction_with_behavior(TransactionBehavior::Immediate)
                    .map_err(backend)?;
                tables::purge(&tx, &upto)?;
                tx.commit().map_err(backend)
            })
            .await
    }
}
