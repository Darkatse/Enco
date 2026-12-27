//! What a node that keeps copies of trees asks of another, and what that one answers from its
//! own.
//!
//! The question says how far each copy goes, and the answer brings what follows, as soon as
//! something does, or what there is now when the question does not wait. So the node that is asked
//! knows how far the other has come. A node answers from the trees it has, whether it holds them or
//! keeps copies itself. Both are JSON; the format is part of what a Space version covers. The trees
//! also take the inputs that other nodes hand over.
use super::{Kind, SessionExchange};
use crate::{
    link::{MESSAGE_MAX_BYTES, Unreached},
    sqlite::Ordered,
    store::{
        BackendResult, Database, accept, encode,
        evidence::{compress, decompress},
        plans,
        tree_commits::{self, AcceptedOn, CopyEnd, ToldCommit},
    },
};
use enco_core::{ContextPlan, EntryBody, Event, NodeId, SessionId, TreePos};
use enco_kernel::{Accepted, SessionChanges, StoreError};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};
use tokio::sync::{broadcast, watch};

/// The most bytes an answer takes before it is compressed, so that it fits in a message however
/// little it compresses.
const ANSWER_MAX_BYTES: usize = MESSAGE_MAX_BYTES - 64 * 1024;

/// A question for the commits that follow copies of trees.
#[derive(Debug, Serialize, Deserialize)]
pub(in crate::store) struct CommitsQuestion {
    /// Where the copies end.
    pub(in crate::store) copies: Vec<CopyEnd>,
    /// Whether the answer waits until something follows one of them.
    pub(in crate::store) waits: bool,
}

/// What comes next for a copy of one tree.
#[derive(Debug, Serialize, Deserialize)]
pub(in crate::store) struct CopyNext {
    /// The tree, by its root.
    pub(in crate::store) root: SessionId,
    pub(in crate::store) next: Next,
}

/// What follows the last commit the copy has, or the one the same answer brought before.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(in crate::store) enum Next {
    /// The next commit, with the one right before it.
    Commit {
        told: ToldCommit,
        /// The complete plans its facts name, in their order.
        plans: Vec<ContextPlan>,
    },
    /// The next commit cannot be given, for this reason, now or when asked again.
    NotGiven(String),
}

/// The trees this node has, as the other members reach them.
pub(in crate::store) struct Trees {
    database: Ordered<Database>,
    /// Where the database tells which trees got a commit.
    changes: broadcast::Sender<SessionId>,
    /// Where the copies that other members keep of trees end, as each last said in a question.
    copies: watch::Sender<BTreeMap<(NodeId, SessionId), TreePos>>,
}

impl Trees {
    /// The trees in `database`, which tells of each commit to one on `changes`.
    pub(in crate::store) fn new(
        database: Ordered<Database>,
        changes: broadcast::Sender<SessionId>,
    ) -> Self {
        Self {
            database,
            changes,
            copies: watch::Sender::default(),
        }
    }

    /// Wait until `member` said that its copy of the tree of `root` ends at `end`.
    pub(super) async fn until_copied(&self, member: NodeId, root: SessionId, end: TreePos) {
        let there = |copies: &BTreeMap<_, _>| copies.get(&(member, root)) == Some(&end);
        // The sender is this node's own, so the wait ends only once the copy is there.
        let _ = self.copies.subscribe().wait_for(there).await;
    }

    /// Remember where `copies`, which `member` keeps, end.
    fn remember(&self, member: NodeId, copies: &[CopyEnd]) {
        self.copies.send_modify(|known| {
            let ends = copies
                .iter()
                .filter_map(|copy| Some((copy.root, copy.last?)));
            known.extend(ends.map(|(root, last)| ((member, root), last)));
        });
    }

    /// Accept `inputs` as any others are, in one transaction, so their Sessions see them together.
    ///
    /// None are taken when the copy they were accepted `on` has something this node does not.
    pub(super) async fn accept(
        &self,
        on: AcceptedOn,
        inputs: Vec<Event>,
    ) -> Result<Option<Vec<Accepted>>, StoreError> {
        let accept = move |database: &mut Database| accept::handed_over(database, on, &inputs);
        self.database.write(accept).await
    }

    /// The answer to the question `body` of `member`: what follows the copies it names, once
    /// something does when it waits for that.
    ///
    /// None when this node cannot read the question or give an answer.
    pub(super) async fn answer(&self, member: NodeId, body: &[u8]) -> Option<Vec<u8>> {
        let answered = async {
            let CommitsQuestion {
                copies: asked,
                waits,
            } = serde_json::from_slice(body).backend()?;
            self.remember(member, &asked);
            // Listened to before the trees are read, so no commit after that is missed.
            let mut changes = SessionChanges::of(&self.changes);
            loop {
                let told = self.next_of_each(&asked).await?;
                if !told.is_empty() || !waits {
                    return tokio::task::spawn_blocking(move || compress(told.as_bytes()))
                        .await
                        .backend()?;
                }
                changes
                    .next_among(|root| asked.iter().any(|copy| copy.root == root))
                    .await;
            }
        };
        answered
            .await
            .inspect_err(
                |error| tracing::error!(%error, "a member's question for commits was not answered"),
            )
            .ok()
    }

    /// What comes next for each of `copies`: one [`CopyNext`] after another, as many as an answer
    /// takes.
    ///
    /// The trees take turns, a commit each, so one with much to tell keeps no other waiting.
    async fn next_of_each(&self, copies: &[CopyEnd]) -> Result<String, StoreError> {
        let mut answer = String::new();
        let mut waiting: VecDeque<_> = copies.iter().copied().collect();
        while let Some(copy) = waiting.pop_front() {
            let root = copy.root;
            let (told, last) = match self.next_of(copy).await {
                Ok(None) => continue,
                Ok(Some((told, pos))) => (told, Some(pos)),
                Err(error) => {
                    let next = Next::NotGiven(error.to_string());
                    (encode(&CopyNext { root, next })?, None)
                }
            };
            if answer.len() + told.len() > ANSWER_MAX_BYTES {
                break;
            }
            answer.push_str(&told);
            if last.is_some() {
                waiting.push_back(CopyEnd { last, ..copy });
            }
        }
        Ok(answer)
    }

    /// The commit that comes next for `copy`, as the [`CopyNext`] that brings it, and where it
    /// stands; none when none does yet.
    ///
    /// Fails when it cannot be read whole, or takes more than an answer carries.
    async fn next_of(&self, copy: CopyEnd) -> Result<Option<(String, TreePos)>, StoreError> {
        let root = copy.root;
        let next = move |connection: &_| tree_commits::next(connection, copy);
        let Some(told) = self.database.read(next).await? else {
            return Ok(None);
        };
        let pos = told.commit.pos;
        let mut plans = Vec::new();
        for plan in told.commit.change.facts().filter_map(EntryBody::plan) {
            plans.push(plans::recorded(&self.database, plan).await?);
        }
        let next = Next::Commit { told, plans };
        let told = encode(&CopyNext { root, next })?;
        if told.len() > ANSWER_MAX_BYTES {
            return Err(StoreError::backend(format!(
                "commit {pos:?} to tree {root} takes {} bytes, and an answer between nodes \
                 carries at most {ANSWER_MAX_BYTES}",
                told.len()
            )));
        }
        Ok(Some((told, pos)))
    }
}

impl SessionExchange {
    /// The answer of `member` to `question`: the commits that follow where each copy ends, each
    /// tree's in order.
    ///
    /// When the question waits, the answer comes as soon as there is something, for as long as the
    /// connection lasts, and dropping the future gives the question up. Otherwise it comes at once,
    /// and may be that there is nothing. An answer this node does not read counts as no answer.
    pub(in crate::store) async fn commits(
        &self,
        member: NodeId,
        question: &CommitsQuestion,
    ) -> Result<Vec<CopyNext>, Unreached> {
        let unanswered = |error: StoreError| Unreached::Unanswered {
            reason: error.to_string(),
        };
        let question = encode(question).map_err(unanswered)?;
        let answer = self.ask(member, Kind::Commits, &question).await?;
        decoded(answer).await.map_err(unanswered)
    }
}

/// What a member tells in its answer `bytes`; fails when they are not one.
async fn decoded(bytes: Vec<u8>) -> Result<Vec<CopyNext>, StoreError> {
    tokio::task::spawn_blocking(move || {
        serde_json::Deserializer::from_slice(&decompress(&bytes)?)
            .into_iter()
            .collect::<Result<_, _>>()
            .backend()
    })
    .await
    .backend()?
}
