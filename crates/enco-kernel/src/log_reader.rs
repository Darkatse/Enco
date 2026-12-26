//! Reading a Session's Log as it grows.
use crate::{KernelError, Store, StoreError};
use enco_core::{Entry, LogPos, SessionId};
use std::{collections::VecDeque, sync::Arc};

/// A reader of one Session's Log, which gives each entry once, in order, as it is committed.
///
/// It reads from the store at its own position, so it misses nothing however far it falls behind.
/// Only what a takeover left out and a second one brings back may stand before that position, and
/// the reader does not go back for it.
pub struct LogReader {
    store: Arc<dyn Store>,
    session: SessionId,
    /// The position of the last entry read from the store.
    at: Option<LogPos>,
    /// Whether that entry ended the Log.
    ended: bool,
    /// The entries read from the store and not given yet.
    read: VecDeque<Entry>,
}

impl LogReader {
    /// A reader of what `session` commits from now on.
    pub(crate) async fn from_now(
        store: Arc<dyn Store>,
        session: SessionId,
    ) -> Result<Self, KernelError> {
        let last = store.log_before(session, None, 1).await?.pop();
        Ok(Self {
            store,
            session,
            at: last.as_ref().map(|entry| entry.pos),
            ended: last.is_some_and(|entry| entry.body.ends_log()),
            read: VecDeque::new(),
        })
    }

    /// The next entry, once it is committed; none once the Log has ended.
    ///
    /// Fails with [`KernelError::SessionGone`] once this node has the Session no more.
    ///
    /// Dropping the future before it resolves loses no entry: the next call gives it.
    pub async fn next(&mut self) -> Result<Option<Entry>, KernelError> {
        loop {
            if let Some(entry) = self.read.pop_front() {
                return Ok(Some(entry));
            }
            if self.ended {
                return Ok(None);
            }
            // Listened to before the Log is read, so a commit that comes after the read is heard
            // of.
            let mut changes = self.store.log_changes();
            let read = self.store.log(self.session, self.at).await;
            let read = read.map_err(|error| match error {
                // It was there when this reader began.
                StoreError::UnknownSession(session) => KernelError::SessionGone(session),
                error => error.into(),
            })?;
            let Some(last) = read.last() else {
                changes.wait_for(self.session).await;
                continue;
            };
            self.at = Some(last.pos);
            self.ended = last.body.ends_log();
            self.read = read.into();
        }
    }
}
