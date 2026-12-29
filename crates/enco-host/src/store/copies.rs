//! Keeping this node's copies of what other nodes hold in step with their holders: the trees of
//! Sessions, and the connections of channel accounts.
//!
//! The node asks each other full node one question at a time: what follows its copies of what that
//! node holds. A copy that cannot advance stops and says why, until the host restarts or its tree
//! or account gets another holder, and keeps no other from advancing.
mod connections;
mod trees;

use super::{
    SpaceStore, StoreError,
    exchange::{ASK_AGAIN_PAUSE, Exchange, ObtainError},
    session_exchange::{NextQuestion, SessionExchange, ToldNext},
};
use crate::{
    following::Following,
    link::{Unreached, is_connected},
};
use connections::{ConnectionCopies, Taken};
use enco_core::{ChannelAccount, Epoch, NodeId, SessionId};
use enco_kernel::{SessionChange, SessionChanges};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};
use tokio::sync::{broadcast, watch};
use tokio_util::sync::CancellationToken;
use trees::TreeCopies;
#[cfg(test)]
pub(super) use trees::{carry_out_in, due};

/// This node's copies of some things that stopped, by what each is a copy of: the hold in which it
/// did, and why.
#[derive(Debug, Clone)]
pub(super) struct StoppedCopies<K>(BTreeMap<K, (Epoch, String)>);

impl<K> Default for StoppedCopies<K> {
    fn default() -> Self {
        Self(BTreeMap::new())
    }
}

impl<K: Ord> StoppedCopies<K> {
    /// Why the copy of `original`, which is in the hold `hold`, takes nothing more; none while it
    /// goes on.
    ///
    /// One that stopped in an earlier hold goes on: the holder of a later one may be able to tell
    /// what comes next.
    pub(super) fn reason(&self, original: &K, hold: Epoch) -> Option<&str> {
        let (stopped_in, reason) = self.0.get(original)?;
        (*stopped_in == hold).then_some(reason)
    }
}

/// This node's copies of what other nodes hold, and what advances them.
pub(super) struct Copies {
    trees: TreeCopies,
    connections: ConnectionCopies,
    exchange: Arc<Exchange>,
    /// What asks the holders what comes next.
    sessions: Arc<SessionExchange>,
    /// Changes whenever this node applied the control plane, which may bring something to follow
    /// or change who holds it.
    applied: watch::Receiver<Option<u64>>,
    /// Tells which trees changed here, and which will not for their copies stopped.
    tree_changes: broadcast::Sender<SessionId>,
}

/// Why this node could not follow a member just now.
#[derive(Debug, thiserror::Error)]
enum FollowError {
    /// The member gave no answer.
    #[error(transparent)]
    Unreached(#[from] Unreached),
    /// This node's own store failed.
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// Why a copy did not advance.
#[derive(Debug, thiserror::Error)]
enum AdvanceError {
    /// Its holder gave no answer. The copy advances once it does.
    #[error(transparent)]
    Unreached(#[from] Unreached),
    /// Its holder could not give what comes next, or the content that names, for this reason.
    #[error("its holder could not give what comes next: {0}")]
    NotGiven(String),
    /// This node's own store failed.
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl From<ObtainError> for AdvanceError {
    fn from(error: ObtainError) -> Self {
        match error {
            ObtainError::Unreached(unreached) => Self::Unreached(unreached),
            ObtainError::Unreadable(_) => Self::NotGiven(error.to_string()),
            ObtainError::Store(error) => Self::Store(error),
        }
    }
}

/// The accounts whose connections cannot go on before this node has more of a tree.
struct WaitingForTrees {
    /// The root of that tree, by the account.
    roots: BTreeMap<ChannelAccount, SessionId>,
    /// Tells which trees changed here, or stopped.
    changes: SessionChanges,
}

impl WaitingForTrees {
    /// Resolve once a tree that some wait for may have changed, or its copy stopped, and have those
    /// wait no more.
    async fn next_change(&mut self) {
        let Self { roots, changes } = self;
        let waited_for = |root| roots.values().any(|tree| *tree == root);
        match changes.next_among(waited_for).await {
            SessionChange::One(root) => roots.retain(|_, tree| *tree != root),
            SessionChange::Any => roots.clear(),
        }
    }
}

impl Copies {
    /// The copies that the node of `space` keeps there, with the content they name.
    ///
    /// The holders are asked through `sessions`. Which trees changed there is told on
    /// `tree_changes`.
    pub(super) fn new(
        space: &SpaceStore,
        sessions: Arc<SessionExchange>,
        tree_changes: broadcast::Sender<SessionId>,
    ) -> Self {
        Self {
            trees: TreeCopies::new(space, Arc::clone(&sessions)),
            connections: ConnectionCopies::new(space, Arc::clone(&sessions)),
            exchange: Arc::clone(&space.exchange),
            sessions,
            applied: space.published.applied(),
            tree_changes,
        }
    }

    /// The copies of trees that stopped, by the root of each.
    pub(super) fn stopped_trees(&self) -> StoppedCopies<SessionId> {
        self.trees.stopped()
    }

    /// Why the copy of the connection of `account`, which is in the hold `hold`, takes nothing
    /// more; none while it goes on.
    pub(super) fn connection_stopped(
        &self,
        account: &ChannelAccount,
        hold: Epoch,
    ) -> Option<String> {
        self.connections.stopped(account, hold)
    }

    /// Follow what the other members hold; shut down, it ends after the commit it is writing.
    pub(super) fn follow(self: Arc<Self>) -> Following {
        Following::start(|stop| async move {
            let follow = |member| Arc::clone(&self).follow_member(member, stop.clone());
            self.exchange.with_each_full_node(&stop, follow).await;
        })
    }

    /// Follow what `member` holds until `stop`, or until it is no member any more.
    async fn follow_member(self: Arc<Self>, member: NodeId, stop: CancellationToken) {
        let mut applied = self.applied.clone();
        let mut waiting = WaitingForTrees {
            roots: BTreeMap::new(),
            changes: SessionChanges::of(&self.tree_changes),
        };
        while !stop.is_cancelled() && self.exchange.is_full_node(member) {
            let followed = self.follow_once(member, &mut applied, &mut waiting, &stop);
            match followed.await {
                Ok(()) => continue,
                Err(FollowError::Unreached(unreached)) => {
                    tracing::debug!(%member, %unreached, "a member did not tell what follows");
                }
                Err(FollowError::Store(error)) => {
                    tracing::error!(%error, "where this node's copies end was not read");
                }
            }
            let pause = tokio::time::sleep(ASK_AGAIN_PAUSE);
            stop.run_until_cancelled(pause).await;
        }
    }

    /// Ask `member` once what follows this node's copies of what it holds, and advance them by what
    /// it tells.
    ///
    /// The question is dropped at `stop`, and when `applied` changes: there may be other things to
    /// ask for then. A connection that is `waiting` for a tree is asked for again once that
    /// changes.
    async fn follow_once(
        &self,
        member: NodeId,
        applied: &mut watch::Receiver<Option<u64>>,
        waiting: &mut WaitingForTrees,
        stop: &CancellationToken,
    ) -> Result<(), FollowError> {
        // Seen before the copies are read, so a change after that drops the question.
        applied.mark_unchanged();
        let mut connections = self.connections.to_follow(member).await?;
        connections.retain(|end| !waiting.roots.contains_key(&end.account));
        let question = NextQuestion {
            trees: self.trees.to_follow(member).await?,
            connections,
            waits: true,
        };
        let told = tokio::select! {
            told = self.ask(member, &question) => told?,
            Ok(()) = applied.changed() => {
                waiting.roots.clear();
                return Ok(());
            }
            () = waiting.next_change() => return Ok(()),
            () = stop.cancelled() => return Ok(()),
        };
        let (mut of_trees, mut of_connections) = (Vec::new(), Vec::new());
        for told in told {
            match told {
                ToldNext::Tree(next) => of_trees.push(next),
                ToldNext::Connection(next) => of_connections.push(next),
            }
        }
        let trees = self.trees.take(member, &question.trees, of_trees, stop);
        for root in trees.await? {
            // Whoever waits for more of it, here or for another member, goes on without.
            let _ = self.tree_changes.send(root);
        }
        let stopped = self.trees.stopped_roots().await?;
        for told in of_connections {
            let mut asked = question.connections.iter();
            let Some(end) = asked.find(|end| end.account == told.account) else {
                continue;
            };
            let taken = self
                .connections
                .take(member, end.hold, told, &stopped, stop);
            if let Taken::WaitsFor(root) = taken.await? {
                waiting.roots.insert(end.account.clone(), root);
            }
        }
        Ok(())
    }

    /// The answer of `member` to `question`; it never comes when that asks for nothing.
    async fn ask(
        &self,
        member: NodeId,
        question: &NextQuestion,
    ) -> Result<Vec<ToldNext>, Unreached> {
        if question.is_empty() {
            return std::future::pending().await;
        }
        self.sessions.what_follows(member, question).await
    }

    /// Bring this node's copy of the tree of `root`, which another node holds, as far as the full
    /// nodes this node is connected with now have the tree.
    ///
    /// The copy then ends where the furthest of them does, the latest hold first, and this node has
    /// the inputs that wait there. One that stopped stays where it is.
    pub(super) async fn gather_tree(&self, root: SessionId) -> Result<(), StoreError> {
        for member in self.connected() {
            while self.trees.gather_from(member, root).await? {}
        }
        Ok(())
    }

    /// As [`Self::gather_tree`], of the connection of `account`, with as much of each tree as it
    /// takes. Where that is not to be had, the connection goes on without.
    pub(super) async fn gather_connection(
        &self,
        account: &ChannelAccount,
    ) -> Result<(), StoreError> {
        for member in self.connected() {
            let mut gathered = BTreeSet::new();
            while let Some(taken) = self
                .connections
                .gather_from(member, account, &gathered)
                .await?
            {
                match taken {
                    Taken::Done => gathered.clear(),
                    Taken::WaitsFor(root) => {
                        self.gather_tree(root).await?;
                        gathered.insert(root);
                    }
                }
            }
        }
        Ok(())
    }

    /// The full nodes this node is connected with now.
    fn connected(&self) -> impl Iterator<Item = NodeId> {
        let links = self.exchange.links();
        let members: Vec<_> = links.keys().copied().collect();
        members.into_iter().filter(move |member| {
            is_connected(&links, *member) && self.exchange.is_full_node(*member)
        })
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
