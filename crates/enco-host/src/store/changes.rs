//! Telling which Sessions and trees the store changed, once the transaction that did has committed.
use super::{BackendResult, database::Database};
use crate::limits::SESSION_CHANGES_CAPACITY;
use enco_core::{NodeId, SessionId};
use enco_kernel::StoreError;
use rusqlite::{Transaction, TransactionBehavior};
use std::{collections::BTreeSet, ops::Deref};
use tokio::sync::{broadcast, watch};

/// Where the store tells what it changed: one sender for each kind of change.
#[derive(Clone)]
pub(super) struct ChangeSenders {
    /// The Sessions whose Log got entries.
    pub(super) log: broadcast::Sender<SessionId>,
    /// The Sessions whose Inbox got an input.
    pub(super) inbox: broadcast::Sender<SessionId>,
    /// The trees that got a commit or an input, each by its root; the archive of a child is a
    /// commit too, and changes no Log.
    pub(super) tree: broadcast::Sender<SessionId>,
    /// Told whenever the connection of some channel account got a commit; there are few of them, so
    /// whoever follows looks at each.
    pub(super) connection: watch::Sender<()>,
}

impl Default for ChangeSenders {
    fn default() -> Self {
        Self {
            log: broadcast::Sender::new(SESSION_CHANGES_CAPACITY),
            inbox: broadcast::Sender::new(SESSION_CHANGES_CAPACITY),
            tree: broadcast::Sender::new(SESSION_CHANGES_CAPACITY),
            connection: watch::Sender::new(()),
        }
    }
}

/// A transaction that may give Sessions entries or inputs, and tells which it gave some once it
/// has committed.
///
/// The functions that commit to a tree and the one that writes to an Inbox take it and note what
/// they changed, so whoever calls them need not. Dropped without a commit, it writes nothing and
/// tells nothing.
pub(super) struct SessionTransaction<'a> {
    tx: Transaction<'a>,
    node: NodeId,
    change_senders: &'a ChangeSenders,
    log: BTreeSet<SessionId>,
    inbox: BTreeSet<SessionId>,
    tree: BTreeSet<SessionId>,
    connection: bool,
}

impl Database {
    /// Begin a transaction that may give Sessions entries or inputs.
    pub(super) fn session_transaction(&mut self) -> Result<SessionTransaction<'_>, StoreError> {
        Ok(SessionTransaction {
            tx: self
                .connection
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .backend()?,
            node: self.node,
            change_senders: &self.change_senders,
            log: BTreeSet::new(),
            inbox: BTreeSet::new(),
            tree: BTreeSet::new(),
            connection: false,
        })
    }
}

impl SessionTransaction<'_> {
    /// The node whose store this writes to.
    pub(super) fn node(&self) -> NodeId {
        self.node
    }

    /// Note that `session`'s Log got entries in this transaction.
    pub(super) fn log_changed(&mut self, session: SessionId) {
        self.log.insert(session);
    }

    /// Note that `session`'s Inbox got an input in this transaction.
    pub(super) fn inbox_changed(&mut self, session: SessionId) {
        self.inbox.insert(session);
    }

    /// Note that the tree of `root` got a commit or an input in this transaction.
    pub(super) fn tree_changed(&mut self, root: SessionId) {
        self.tree.insert(root);
    }

    /// Note that the connection of a channel account got a commit in this transaction.
    pub(super) fn connection_changed(&mut self) {
        self.connection = true;
    }

    /// Commit, then tell of each change noted.
    pub(super) fn commit(self) -> Result<(), StoreError> {
        self.tx.commit().backend()?;
        for (changed, sender) in [
            (self.log, &self.change_senders.log),
            (self.inbox, &self.change_senders.inbox),
            (self.tree, &self.change_senders.tree),
        ] {
            for session in changed {
                // With no one listening there is no one to tell.
                let _ = sender.send(session);
            }
        }
        if self.connection {
            self.change_senders.connection.send_replace(());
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
