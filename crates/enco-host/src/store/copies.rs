//! Keeping this node's copies of the trees that other nodes hold in step with their holders.
//!
//! The node asks each other member one question at a time: what follows its copies of the trees
//! that member holds. A copy advances by one commit at a time, each written in a transaction of
//! its own once the node has the content the commit names, as far as the holder has it. Where a
//! copy ends is read from the database, so a question names how far the node has come, and nothing
//! else is remembered. A copy that cannot advance stops and says why until the host restarts, and
//! keeps no other from advancing.
use super::{
    Database, StoreError,
    content::{Content, Contents},
    exchange::{CopyNext, Exchange, GetAnswer, Next},
    plans,
    tree_commits::{self, CopyEnd},
};
use crate::{following::Following, link::Unreached, sqlite::Ordered};
use enco_core::{ContentHash, ContextPlan, EntryBody, NodeId, SessionId, TreeChange, TreeCommit};
use enco_kernel::PlanWrite;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};
use tokio::{sync::watch, task::JoinSet};
use tokio_util::sync::CancellationToken;

/// How long the node waits before it asks a member again that gave no answer.
const ASK_AGAIN_PAUSE: Duration = Duration::from_secs(1);

/// Why this node's copies of some trees stopped, by the root of each.
pub(super) type StoppedCopies = BTreeMap<SessionId, String>;

/// This node's copies of the trees that other nodes hold, and what advances them.
pub(super) struct Copies {
    node: NodeId,
    database: Ordered<Database>,
    contents: Arc<Contents>,
    exchange: Arc<Exchange>,
    /// Changes whenever this node applied the control plane, which may bring a tree to follow or
    /// change who holds one.
    applied: watch::Receiver<Option<u64>>,
    stopped: Mutex<StoppedCopies>,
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
    /// Its holder could not give the next commit, or the content that names, for this reason.
    #[error("its holder could not give what comes next: {0}")]
    NotGiven(String),
    /// This node's own store failed.
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl Copies {
    /// The copies that `node`, which is this node, keeps in `database`, with the content they
    /// name in `contents`; the holders are reached over `exchange`.
    pub(super) fn new(
        node: NodeId,
        database: Ordered<Database>,
        contents: Arc<Contents>,
        exchange: Arc<Exchange>,
        applied: watch::Receiver<Option<u64>>,
    ) -> Self {
        Self {
            node,
            database,
            contents,
            exchange,
            applied,
            stopped: Mutex::default(),
        }
    }

    /// Why the copies that stopped did, by the root of each.
    pub(super) fn stopped(&self) -> StoppedCopies {
        self.lock().clone()
    }

    /// Follow the trees that the other members hold; shut down, it ends after the commit it is
    /// writing.
    pub(super) fn follow(self: Arc<Self>) -> Following {
        Following::start(|stop| self.follow_members(stop))
    }

    /// Follow each other member, from when it is one, until `stop`.
    async fn follow_members(self: Arc<Self>, stop: CancellationToken) {
        let mut nodes = self.exchange.nodes();
        let mut followed = BTreeSet::from([self.node]);
        let mut following = JoinSet::new();
        loop {
            let members = nodes.borrow_and_update().members.clone();
            for member in members {
                if followed.insert(member.node) {
                    following.spawn(Arc::clone(&self).follow_member(member.node, stop.clone()));
                }
            }
            let changed = stop.run_until_cancelled(nodes.changed()).await;
            if !matches!(changed, Some(Ok(()))) {
                break;
            }
        }
        stop.cancelled().await;
        while let Some(ended) = following.join_next().await {
            if let Err(error) = ended
                && let Ok(panic) = error.try_into_panic()
            {
                std::panic::resume_unwind(panic);
            }
        }
    }

    /// Follow the trees `member` holds until `stop`, or until it is no member any more.
    async fn follow_member(self: Arc<Self>, member: NodeId, stop: CancellationToken) {
        let mut applied = self.applied.clone();
        while !stop.is_cancelled() && self.exchange.member_name(member).is_some() {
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
        let copies = self.to_follow(member).await?;
        let told = tokio::select! {
            told = self.ask(member, &copies) => told?,
            Ok(()) = applied.changed() => return Ok(()),
            () = stop.cancelled() => return Ok(()),
        };
        Ok(self.take(member, told, stop).await?)
    }

    /// Where this node's copies of the trees `member` holds end, of those to follow: the
    /// unfinished ones that have not stopped.
    async fn to_follow(&self, member: NodeId) -> Result<Vec<CopyEnd>, StoreError> {
        let unfinished = move |connection: &_| tree_commits::unfinished(connection, member);
        let mut copies = self.database.read(unfinished).await?;
        let stopped = self.lock();
        copies.retain(|copy| !stopped.contains_key(&copy.root));
        Ok(copies)
    }

    /// What follows `copies`, whose trees `member` holds, as soon as something does; it never
    /// comes when there are none.
    async fn ask(&self, member: NodeId, copies: &[CopyEnd]) -> Result<Vec<CopyNext>, Unreached> {
        if copies.is_empty() {
            return std::future::pending().await;
        }
        self.exchange.commits(member, copies).await
    }

    /// Advance the copies by what `member` told, in order, until `stop`.
    ///
    /// A copy that cannot advance is stopped, and what was told of its tree after that is passed
    /// over.
    async fn take(
        &self,
        member: NodeId,
        told: Vec<CopyNext>,
        stop: &CancellationToken,
    ) -> Result<(), Unreached> {
        for CopyNext { root, next } in told {
            if self.lock().contains_key(&root) {
                continue;
            }
            match self.advance(member, root, next, stop).await {
                Ok(()) => {}
                Err(AdvanceError::Unreached(unreached)) => return Err(unreached),
                Err(error) => self.stop_copy(root, error.to_string()),
            }
        }
        Ok(())
    }

    /// Advance the copy of the tree of `root` by `next`, which `member`, its holder, told.
    ///
    /// It stays where it is when `stop` comes before the content of the commit is here.
    async fn advance(
        &self,
        member: NodeId,
        root: SessionId,
        next: Next,
        stop: &CancellationToken,
    ) -> Result<(), AdvanceError> {
        let (commit, plans) = match next {
            Next::Commit { commit, plans } => (commit, plans),
            Next::NotGiven(reason) => return Err(AdvanceError::NotGiven(reason)),
        };
        let fetching = self.fetch(member, &commit);
        let Some(fetched) = stop.run_until_cancelled(fetching).await else {
            return Ok(());
        };
        fetched?;
        Ok(self.write(root, commit, plans).await?)
    }

    /// Have this node hold the content `commit` names, as far as `member`, which made it, does.
    ///
    /// Content the member lacks is not waited for: what a long result was kept in may have been
    /// removed since, and the copy lacks what its holder lacks.
    async fn fetch(&self, member: NodeId, commit: &TreeCommit) -> Result<(), AdvanceError> {
        let named: BTreeSet<ContentHash> =
            commit.change.facts().flat_map(EntryBody::blobs).collect();
        for hash in named {
            let content = Content::blob(hash);
            if self.contents.read(content).await?.is_some() {
                continue;
            }
            match self.exchange.get(member, content).await? {
                GetAnswer::Held(bytes) if ContentHash::of(&bytes) == hash => {
                    self.contents.put(content.kind, &bytes).await?;
                }
                GetAnswer::Held(_) => tracing::warn!(
                    %member,
                    %hash,
                    "a member gave other bytes than the content's address names"
                ),
                GetAnswer::NotHeld => {
                    tracing::info!(%member, %hash, "a commit names content its holder lacks");
                }
                GetAnswer::Unreadable(reason) => return Err(AdvanceError::NotGiven(reason)),
            }
        }
        Ok(())
    }

    /// Write `commit` into this node's copy of the tree of `root`, with the `plans` it names.
    async fn write(
        &self,
        root: SessionId,
        commit: TreeCommit,
        plans: Vec<ContextPlan>,
    ) -> Result<(), StoreError> {
        let mut prepared = Vec::new();
        if let TreeChange::Appended { session, .. } = &commit.change {
            for plan in plans {
                let plan = Arc::new(PlanWrite::new(plan)?);
                prepared.extend(plans::prepare(&self.database, *session, plan).await?);
            }
        }
        let write = move |database: &mut Database| {
            let mut tx = database.session_transaction()?;
            for plan in prepared {
                plan.insert(&tx)?;
            }
            tree_commits::copy(&mut tx, root, &commit)?;
            tx.commit()
        };
        self.database.write(write).await
    }

    /// Have the copy of the tree of `root` take no further commit until the host restarts, for
    /// `reason`.
    fn stop_copy(&self, root: SessionId, reason: String) {
        tracing::error!(%root, %reason, "this node's copy of a tree stopped");
        self.lock().insert(root, reason);
    }

    fn lock(&self) -> MutexGuard<'_, StoppedCopies> {
        self.stopped.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
