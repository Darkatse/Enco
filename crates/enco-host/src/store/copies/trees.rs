//! This node's copies of the trees that other nodes hold, a commit at a time.
//!
//! Each commit is written in a transaction of its own once the node has the content the commit
//! names, as far as the holder has it. A commit that two members told of, as its tree went from one
//! to the other, is taken once. Where a copy ends is read from the database, so a question names
//! how far the node has come.
//!
//! After the last commit come the inputs that still wait for the tree, which this node then has in
//! its own Inbox as if it had accepted them. How many of them a member has told of is remembered in
//! memory alone: after a restart it tells of all that still wait again, and each is accepted once.
//!
//! The copy may not end right before a commit it is told of. It first cuts what a takeover left out
//! of the tree, and tells the tree of what this node did of that. While others still come before
//! the commit, it asks again from where it ends.
use super::{AdvanceError, StoppedCopies, lock};
use crate::{
    link::Unreached,
    sqlite::Ordered,
    store::{
        Database, SpaceStore, StoreError,
        changes::SessionTransaction,
        content::Contents,
        exchange::Exchange,
        forks::{self, Fork},
        plans,
        session_exchange::{Next, NextQuestion, SessionExchange, ToldNext, TreeNext, TreeProgress},
        sessions,
        tree_commits::{self, ToldCommit, TreeEnd},
    },
};
use enco_core::{ContextPlan, EntryBody, Event, NodeId, SessionId, TreeChange};
use enco_kernel::PlanWrite;
use enco_space::FollowStep;
use rusqlite::Connection;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex},
};
use tokio_util::sync::CancellationToken;

/// The copies of trees, and what they need to advance.
pub(super) struct TreeCopies {
    node: NodeId,
    database: Ordered<Database>,
    contents: Arc<Contents>,
    exchange: Arc<Exchange>,
    /// What takes the inputs that a member tells of.
    sessions: Arc<SessionExchange>,
    stopped: Mutex<StoppedCopies<SessionId>>,
    /// The number of the last waiting input that each member told of, for each tree.
    told_inputs: Mutex<BTreeMap<(NodeId, SessionId), u64>>,
}

impl TreeCopies {
    pub(super) fn new(space: &SpaceStore, sessions: Arc<SessionExchange>) -> Self {
        Self {
            node: space.member.node,
            database: space.database.clone(),
            contents: Arc::clone(&space.contents),
            exchange: Arc::clone(&space.exchange),
            sessions,
            stopped: Mutex::default(),
            told_inputs: Mutex::default(),
        }
    }

    /// The copies that stopped, by the root of each.
    pub(super) fn stopped(&self) -> StoppedCopies<SessionId> {
        lock(&self.stopped).clone()
    }

    /// The roots of the trees whose copies stopped, and take nothing more for now.
    pub(super) async fn stopped_roots(&self) -> Result<BTreeSet<SessionId>, StoreError> {
        let stopped = self.stopped();
        let still = move |connection: &_| {
            let mut roots = BTreeSet::new();
            for root in stopped.0.keys() {
                let hold = sessions::recorded(connection, *root)?.binding.epoch;
                if stopped.reason(root, hold).is_some() {
                    roots.insert(*root);
                }
            }
            Ok(roots)
        };
        self.database.read(still).await
    }

    /// Have the copy of the tree of `root` take what `member` has after where it ends; whether
    /// there was anything it could take.
    pub(super) async fn gather_from(
        &self,
        member: NodeId,
        root: SessionId,
    ) -> Result<bool, StoreError> {
        let end = move |connection: &_| {
            Ok(TreeEnd {
                root,
                hold: sessions::recorded(connection, root)?.binding.epoch,
                last: tree_commits::last(connection, root)?,
            })
        };
        let copy = self.database.read(end).await?;
        if self.is_stopped(&copy) {
            return Ok(false);
        }
        let before = self.progress(member, copy);
        let never = CancellationToken::new();
        let taken = async {
            let question = NextQuestion {
                trees: vec![before],
                connections: Vec::new(),
                waits: false,
            };
            let told = self.sessions.what_follows(member, &question).await?;
            let told = told.into_iter().filter_map(|told| match told {
                ToldNext::Tree(next) => Some(next),
                ToldNext::Connection(_) => None,
            });
            self.advance_each(member, &question.trees, told.collect(), &never)
                .await
        };
        match taken.await {
            Ok(failed) if failed.0.is_empty() => {
                let copy = self.database.read(end).await?;
                Ok(self.progress(member, copy) != before)
            }
            // Another member may have more, and the holder itself may tell it later.
            Ok(failed) => {
                tracing::warn!(%member, failed = ?failed.0, "not all that a member has of a tree was taken");
                Ok(false)
            }
            Err(unreached) => {
                tracing::debug!(%member, %unreached, "a member did not tell all it has of a tree");
                Ok(false)
            }
        }
    }

    /// How far this node has come with the trees `member` holds, of those to follow: the unfinished
    /// ones whose copies have not stopped.
    pub(super) async fn to_follow(&self, member: NodeId) -> Result<Vec<TreeProgress>, StoreError> {
        let unfinished = move |connection: &_| tree_commits::unfinished(connection, member);
        let mut copies = self.database.read(unfinished).await?;
        copies.retain(|copy| !self.is_stopped(copy));
        let progress = copies.into_iter().map(|copy| self.progress(member, copy));
        Ok(progress.collect())
    }

    /// How far this node has come with the tree of `copy`, as it asks `member` for the rest.
    fn progress(&self, member: NodeId, copy: TreeEnd) -> TreeProgress {
        let told = lock(&self.told_inputs);
        let input = told.get(&(member, copy.root)).copied();
        TreeProgress { copy, input }
    }

    /// Whether `copy` stopped in the hold the tree is in now.
    fn is_stopped(&self, copy: &TreeEnd) -> bool {
        let stopped = lock(&self.stopped);
        stopped.reason(&copy.root, copy.hold).is_some()
    }

    /// Advance the copies in `asked` by what `member` told of them, until `stop`; returns the roots
    /// of those that stopped.
    ///
    /// A copy that cannot take what comes next stops, and says why.
    pub(super) async fn take(
        &self,
        member: NodeId,
        asked: &[TreeProgress],
        told: Vec<TreeNext>,
        stop: &CancellationToken,
    ) -> Result<Vec<SessionId>, Unreached> {
        let StoppedCopies(stopped) = self.advance_each(member, asked, told, stop).await?;
        for (root, (_, reason)) in &stopped {
            tracing::error!(%root, %reason, "this node's copy of a tree stopped");
        }
        let roots = stopped.keys().copied().collect();
        lock(&self.stopped).0.extend(stopped);
        Ok(roots)
    }

    /// Advance the copies in `asked` by what `member` told of them, in order, until `stop`; returns
    /// those that cannot take what comes next, and why.
    ///
    /// What was told of a tree after a commit that its copy does not take is passed over. A copy
    /// that others come before is asked for again, from where it ends.
    async fn advance_each(
        &self,
        member: NodeId,
        asked: &[TreeProgress],
        told: Vec<TreeNext>,
        stop: &CancellationToken,
    ) -> Result<StoppedCopies<SessionId>, Unreached> {
        let mut stopped = StoppedCopies::default();
        let copies = asked
            .iter()
            .map(|TreeProgress { copy, .. }| (copy.root, copy.hold));
        let mut taking: BTreeMap<_, _> = copies.collect();
        for TreeNext { root, next } in told {
            let Some(&hold) = taking.get(&root) else {
                continue;
            };
            match self.advance(member, root, next, stop).await {
                Ok(true) => continue,
                Ok(false) => {}
                Err(AdvanceError::Unreached(unreached)) => return Err(unreached),
                Err(error) => {
                    stopped.0.insert(root, (hold, error.to_string()));
                }
            }
            taking.remove(&root);
        }
        Ok(stopped)
    }

    /// Advance the copy of the tree of `root` by `next`, which `member` told; whether what comes
    /// after that may be taken.
    ///
    /// It stays where it is when `stop` comes before the content that `next` names is here.
    async fn advance(
        &self,
        member: NodeId,
        root: SessionId,
        next: Next,
        stop: &CancellationToken,
    ) -> Result<bool, AdvanceError> {
        let (told, plans) = match next {
            Next::Commit { told, plans } => (Arc::new(told), plans),
            Next::Input { on, number, event } => {
                let taking = self.sessions.take(member, on, vec![*event]);
                let Some(taken) = stop.run_until_cancelled(taking).await else {
                    return Ok(false);
                };
                // None is taken by a copy that was cut since: it asks again from where it ends.
                let is_taken = taken?.is_some();
                if is_taken {
                    lock(&self.told_inputs).insert((member, root), number);
                }
                return Ok(is_taken);
            }
            Next::NotGiven(reason) => return Err(AdvanceError::NotGiven(reason)),
        };
        let (node, read) = (self.node, told.clone());
        let due = move |connection: &_| due(connection, node, root, &read);
        let due = Arc::new(self.database.read(due).await?);
        let FollowStep::GoOn { is_next, .. } = due.step else {
            return Ok(true);
        };
        if is_next {
            // The node holds what a commit names before it takes the commit.
            let named = told.commit.change.facts().flat_map(EntryBody::blobs);
            let obtaining = self.exchange.obtain(member, named);
            let Some(obtained) = stop.run_until_cancelled(obtaining).await else {
                return Ok(false);
            };
            obtained?;
        }
        Ok(self.carry_out(root, due, told, plans).await? && is_next)
    }

    /// Do what is `due` of the copy of the tree of `root` for the commit `told`, which names
    /// `plans`; whether that was done, as [`carry_out_in`] says.
    async fn carry_out(
        &self,
        root: SessionId,
        due: Arc<Due>,
        told: Arc<ToldCommit>,
        plans: Vec<ContextPlan>,
    ) -> Result<bool, StoreError> {
        let notice = match &due.fork {
            Some(fork) => {
                forks::notice(&self.database, &self.contents, self.node, root, fork).await?
            }
            None => None,
        };
        let mut prepared = Vec::new();
        if let TreeChange::Appended { session, .. } = &told.commit.change {
            for plan in plans {
                let plan = Arc::new(PlanWrite::new(plan)?);
                prepared.extend(plans::prepare(&self.database, *session, plan).await?);
            }
        }
        let node = self.node;
        let write = move |database: &mut Database| {
            let mut tx = database.session_transaction()?;
            for plan in prepared {
                plan.insert(&tx)?;
            }
            let done = carry_out_in(&mut tx, node, root, &due, &told, notice)?;
            if done {
                tx.commit()?;
            }
            Ok(done)
        };
        self.database.write(write).await
    }
}

/// What is due of a node's copy of a tree as the node is told of a commit to it.
#[derive(Debug, PartialEq)]
pub(in crate::store) struct Due {
    step: FollowStep,
    /// What stands in the copy after the commits that stay; none when nothing does.
    fork: Option<Arc<Fork>>,
}

/// What is due of the copy of the tree of `root` that `node`, whose database this is, keeps, as it
/// is `told` of a commit.
pub(in crate::store) fn due(
    connection: &Connection,
    node: NodeId,
    root: SessionId,
    told: &ToldCommit,
) -> Result<Due, StoreError> {
    let step = tree_commits::step(connection, node, root, told)?;
    let fork = match step {
        FollowStep::GoOn { kept, .. } => forks::find(connection, root, kept)?,
        FollowStep::Pass => None,
    };
    let fork = fork.map(Arc::new);
    Ok(Due { step, fork })
}

/// Do what is `due`: cut the fork, with the `notice` of it for the root, and take the commit that
/// was `told` when it is the next one.
///
/// It is not done when something else is due by now, for the copy changed since. Whoever told of
/// the commit is then asked again.
pub(in crate::store) fn carry_out_in(
    tx: &mut SessionTransaction<'_>,
    node: NodeId,
    root: SessionId,
    due: &Due,
    told: &ToldCommit,
    notice: Option<Event>,
) -> Result<bool, StoreError> {
    if self::due(tx, node, root, told)? != *due {
        return Ok(false);
    }
    if let Some(fork) = &due.fork {
        forks::cut(tx, root, fork, notice)?;
    }
    if let FollowStep::GoOn { is_next: true, .. } = due.step {
        tree_commits::copy(tx, root, &told.commit)?;
    }
    Ok(true)
}
