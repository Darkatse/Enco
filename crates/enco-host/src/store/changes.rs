//! Telling which Sessions the store changed, once the transaction that did has committed.
use super::{BackendResult, database::Database};
use crate::limits::SESSION_CHANGES_CAPACITY;
use enco_core::SessionId;
use enco_kernel::StoreError;
use rusqlite::{Transaction, TransactionBehavior};
use std::{collections::BTreeSet, ops::Deref};
use tokio::sync::broadcast;

/// Where the store tells which Sessions it changed: one sender for each kind of change.
#[derive(Clone)]
pub(super) struct ChangeSenders {
    /// The Sessions whose Log got entries.
    pub(super) log: broadcast::Sender<SessionId>,
    /// The Sessions whose Inbox got an input.
    pub(super) inbox: broadcast::Sender<SessionId>,
}

impl Default for ChangeSenders {
    fn default() -> Self {
        Self {
            log: broadcast::Sender::new(SESSION_CHANGES_CAPACITY),
            inbox: broadcast::Sender::new(SESSION_CHANGES_CAPACITY),
        }
    }
}

/// A transaction that may give Sessions entries or inputs, and tells which it gave some once it
/// has committed.
///
/// The one function that appends to a Log and the one that writes to an Inbox take it and note the
/// Session, so whoever calls them need not. Dropped without a commit, it writes nothing and tells
/// nothing.
pub(super) struct SessionTransaction<'a> {
    tx: Transaction<'a>,
    change_senders: &'a ChangeSenders,
    log: BTreeSet<SessionId>,
    inbox: BTreeSet<SessionId>,
}

impl Database {
    /// Begin a transaction that may give Sessions entries or inputs.
    pub(super) fn session_transaction(&mut self) -> Result<SessionTransaction<'_>, StoreError> {
        Ok(SessionTransaction {
            tx: self
                .connection
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .backend()?,
            change_senders: &self.change_senders,
            log: BTreeSet::new(),
            inbox: BTreeSet::new(),
        })
    }
}

impl SessionTransaction<'_> {
    /// Note that `session`'s Log got entries in this transaction.
    pub(super) fn log_changed(&mut self, session: SessionId) {
        self.log.insert(session);
    }

    /// Note that `session`'s Inbox got an input in this transaction.
    pub(super) fn inbox_changed(&mut self, session: SessionId) {
        self.inbox.insert(session);
    }

    /// Commit, then tell of each Session noted.
    pub(super) fn commit(self) -> Result<(), StoreError> {
        self.tx.commit().backend()?;
        for (changed, sender) in [
            (self.log, &self.change_senders.log),
            (self.inbox, &self.change_senders.inbox),
        ] {
            for session in changed {
                // With no one listening there is no one to tell.
                let _ = sender.send(session);
            }
        }
        Ok(())
    }
}

impl<'a> Deref for SessionTransaction<'a> {
    type Target = Transaction<'a>;

    fn deref(&self) -> &Transaction<'a> {
        &self.tx
    }
}
