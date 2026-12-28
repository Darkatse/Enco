//! Keeping this node's copies of the trees that other nodes hold in step with their holders.
//!
//! The node asks each other full node one question at a time: what follows its copies of the trees
//! that node holds. A copy advances by one commit at a time, each written in a transaction of
//! its own once the node has the content the commit names, as far as the holder has it. A commit
//! that two members told of, as its tree went from one to the other, is taken once. Where a copy
//! ends is read from the database, so a question names how far the node has come.
//!
//! After the last commit come the inputs that still wait for the tree, which this node then has in
//! its own Inbox as if it had accepted them. How many of them a member has told of is remembered in
//! memory alone: after a restart it tells of all that still wait again, and each is accepted once.
//!
//! The copy may not end right before a commit it is told of. It first cuts what a takeover left out
//! of the tree, and tells the tree of what this node did of that. While others still come before
//! the commit, it asks again from where it ends.
//!
//! A copy that cannot advance stops and says why, until the host restarts or the tree changes its
//! holder, and keeps no other from advancing.
use super::{
    Database, SpaceStore, StoreError,
    changes::SessionTransaction,
    content::Contents,
    exchange::{ASK_AGAIN_PAUSE, Exchange, ObtainError},
    forks::{self, Fork},
    plans,
    session_exchange::{CopyNext, Next, NextQuestion, Progress, SessionExchange},
    sessions,
    tree_commits::{self, CopyEnd, ToldCommit},
};
use crate::{
    following::Following,
    link::{LinkState, Unreached},
    sqlite::Ordered,
};
use enco_core::{ContextPlan, EntryBody, Epoch, Event, NodeId, SessionId, TreeChange};
use enco_kernel::PlanWrite;
use enco_space::FollowStep;
use rusqlite::Connection;
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

/// Where this node's copies of some trees stopped, by the root of each.
pub(super) type StoppedCopies = BTreeMap<SessionId, StoppedCopy>;

/// Why a copy of a tree stopped.
#[derive(Debug, Clone)]
pub(super) struct StoppedCopy {
    /// The hold of the tree in which it did.
    hold: Epoch,
    reason: String,
}

impl StoppedCopy {
    /// Why the copy takes nothing more in the hold `hold`; none when it stopped in an earlier one.
    ///
    /// The holder of a later one may be able to tell what comes next.
    pub(super) fn reason_in(&self, hold: Epoch) -> Option<&str> {
        (self.hold == hold).then_some(&*self.reason)
    }
}

/// This node's copies of the trees that other nodes hold, and what advances them.
pub(super) struct Copies {
    node: NodeId,
    database: Ordered<Database>,
    contents: Arc<Contents>,
    exchange: Arc<Exchange>,
    /// What asks the holders what comes next.
    sessions: Arc<SessionExchange>,
    /// Changes whenever this node applied the control plane, which may bring a tree to follow or
    /// change who holds one.
    applied: watch::Receiver<Option<u64>>,
    stopped: Mutex<StoppedCopies>,
    /// The number of the last waiting input that each member told of, for each tree.
    told_inputs: Mutex<BTreeMap<(NodeId, SessionId), u64>>,
}

/// Why this node could not follow a member's trees just now.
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

impl Copies {
    /// The copies that the node of `space` keeps there, with the content they name; the holders are
    /// asked through `sessions`.
    pub(super) fn new(space: &SpaceStore, sessions: Arc<SessionExchange>) -> Self {
        Self {
            node: space.member.node,
            database: space.database.clone(),
            contents: Arc::clone(&space.contents),
            exchange: Arc::clone(&space.exchange),
            sessions,
            applied: space.published.applied(),
            stopped: Mutex::default(),
            told_inputs: Mutex::default(),
        }
    }

    /// Where the copies that stopped did, by the root of each.
    pub(super) fn stopped(&self) -> StoppedCopies {
        lock(&self.stopped).clone()
    }

    /// Follow the trees that the other members hold; shut down, it ends after the commit it is
    /// writing.
    pub(super) fn follow(self: Arc<Self>) -> Following {
        Following::start(|stop| async move {
            let follow = |member| Arc::clone(&self).follow_member(member, stop.clone());
            self.exchange.with_each_full_node(&stop, follow).await;
        })
    }

    /// Follow the trees `member` holds until `stop`, or until it is no member any more.
    async fn follow_member(self: Arc<Self>, member: NodeId, stop: CancellationToken) {
        let mut applied = self.applied.clone();
        while !stop.is_cancelled() && self.exchange.is_full_node(member) {
            match self.follow_once(member, &mut applied, &stop).await {
                Ok(()) => continue,
                Err(FollowError::Unreached(unreached)) => {
                    tracing::debug!(%member, %unreached, "a member did not tell what follows");
                }
                Err(FollowError::Store(error)) => {
                    tracing::error!(%error, "where this node's copies of trees end was not read");
                }
            }
            let pause = tokio::time::sleep(ASK_AGAIN_PAUSE);
            stop.run_until_cancelled(pause).await;
        }
    }

    /// Ask `member` once what follows this node's copies of the trees it holds, and advance them by
    /// what it tells.
    ///
    /// The question is dropped at `stop`, and when `applied` changes: the trees to ask for may be
    /// others then.
    async fn follow_once(
        &self,
        member: NodeId,
        applied: &mut watch::Receiver<Option<u64>>,
        stop: &CancellationToken,
    ) -> Result<(), FollowError> {
        // Seen before the copies are read, so a change after that drops the question.
        applied.mark_unchanged();
        let question = NextQuestion {
            copies: self.to_follow(member).await?,
            waits: true,
        };
        let told = tokio::select! {
            told = self.ask(member, &question) => told?,
            Ok(()) = applied.changed() => return Ok(()),
            () = stop.cancelled() => return Ok(()),
        };
        for (root, copy) in self.take(member, &question.copies, told, stop).await? {
            tracing::error!(%root, reason = %copy.reason, "this node's copy of a tree stopped");
            lock(&self.stopped).insert(root, copy);
        }
        Ok(())
    }

    /// Bring this node's copy of the tree of `root`, which another node holds, as far as the full
    /// nodes this node is connected with now have the tree.
    ///
    /// The copy then ends where the furthest of them does, the latest hold first, and this node has
    /// the inputs that wait there. One that stopped stays where it is.
    pub(super) async fn gather(&self, root: SessionId) -> Result<(), StoreError> {
        let connected = self.exchange.links().into_iter();
        let connected = connected.filter(|(_, state)| *state == LinkState::Connected);
        let with_trees = connected.filter(|(member, _)| self.exchange.is_full_node(*member));
        for (member, _) in with_trees {
            while self.gather_from(member, root).await? {}
        }
        Ok(())
    }

    /// Have the copy of the tree of `root` take what `member` has after where it ends; whether
    /// there was anything it could take.
    async fn gather_from(&self, member: NodeId, root: SessionId) -> Result<bool, StoreError> {
        let end = move |connection: &_| {
            Ok(CopyEnd {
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
                copies: vec![before],
                waits: false,
            };
            let told = self.sessions.what_follows(member, &question).await?;
            self.take(member, &question.copies, told, &never).await
        };
        match taken.await {
            Ok(failed) if failed.is_empty() => {
                let copy = self.database.read(end).await?;
                Ok(self.progress(member, copy) != before)
            }
            // Another member may have more, and the holder itself may tell it later.
            Ok(failed) => {
                tracing::warn!(%member, ?failed, "not all that a member has of a tree was taken");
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
    async fn to_follow(&self, member: NodeId) -> Result<Vec<Progress>, StoreError> {
        let unfinished = move |connection: &_| tree_commits::unfinished(connection, member);
        let mut copies = self.database.read(unfinished).await?;
        copies.retain(|copy| !self.is_stopped(copy));
        let progress = copies.into_iter().map(|copy| self.progress(member, copy));
        Ok(progress.collect())
    }

    /// How far this node has come with the tree of `copy`, as it asks `member` for the rest.
    fn progress(&self, member: NodeId, copy: CopyEnd) -> Progress {
        let told = lock(&self.told_inputs);
        let input = told.get(&(member, copy.root)).copied();
        Progress { copy, input }
    }

    /// Whether `copy` stopped in the hold the tree is in now.
    fn is_stopped(&self, copy: &CopyEnd) -> bool {
        let stopped = lock(&self.stopped);
        let stopped = stopped.get(&copy.root);
        stopped.is_some_and(|stopped| stopped.reason_in(copy.hold).is_some())
    }

    /// The answer of `member` to `question`; it never comes when that asks for no copy.
    async fn ask(
        &self,
        member: NodeId,
        question: &NextQuestion,
    ) -> Result<Vec<CopyNext>, Unreached> {
        if question.copies.is_empty() {
            return std::future::pending().await;
        }
        self.sessions.what_follows(member, question).await
    }

    /// Advance the copies in `asked` by what `member` told of them, in order, until `stop`; returns
    /// those that cannot take what comes next, and why.
    ///
    /// What was told of a tree after a commit that its copy does not take is passed over. A copy
    /// that others come before is asked for again, from where it ends.
    async fn take(
        &self,
        member: NodeId,
        asked: &[Progress],
        told: Vec<CopyNext>,
        stop: &CancellationToken,
    ) -> Result<StoppedCopies, Unreached> {
        let mut stopped = StoppedCopies::new();
        let copies = asked
            .iter()
            .map(|Progress { copy, .. }| (copy.root, copy.hold));
        let mut taking: BTreeMap<_, _> = copies.collect();
        for CopyNext { root, next } in told {
            let Some(&hold) = taking.get(&root) else {
                continue;
            };
            match self.advance(member, root, next, stop).await {
                Ok(true) => continue,
                Ok(false) => {}
                Err(AdvanceError::Unreached(unreached)) => return Err(unreached),
                Err(error) => {
                    let reason = error.to_string();
                    stopped.insert(root, StoppedCopy { hold, reason });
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

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What is due of a node's copy of a tree as the node is told of a commit to it.
#[derive(Debug, PartialEq)]
pub(super) struct Due {
    step: FollowStep,
    /// What stands in the copy after the commits that stay; none when nothing does.
    fork: Option<Arc<Fork>>,
}

/// What is due of the copy of the tree of `root` that `node`, whose database this is, keeps, as it
/// is `told` of a commit.
pub(super) fn due(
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
pub(super) fn carry_out_in(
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
