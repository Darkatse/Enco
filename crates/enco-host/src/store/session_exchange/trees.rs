//! What a node that keeps copies of trees asks of another, and what that one answers from its
//! own.
//!
//! The question says how far each copy goes, and the answer brings what follows, as soon as
//! something does, or what there is now when the question does not wait. What follows the last
//! commit are the inputs that still wait for the tree: when their node is gone, whoever goes on
//! with the tree has them. So the node that is asked knows how far the other has come. A node
//! answers from the trees it has, whether it holds them or keeps copies itself.
//!
//! There is one question at a time between two nodes, and one that asked passes nothing on. So
//! however many inputs wait, a node gets them as fast as it takes them.
//!
//! Both are JSON; the format is part of what a Space version covers. The trees also take the inputs
//! that other nodes hand over.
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
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};
use tokio::sync::{broadcast, watch};

/// The most bytes an answer takes before it is compressed, so that it fits in a message however
/// little it compresses.
const ANSWER_MAX_BYTES: usize = MESSAGE_MAX_BYTES - 64 * 1024;

/// How far a node has come with a tree of the one it asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(in crate::store) struct Progress {
    /// Where its copy ends.
    #[serde(flatten)]
    pub(in crate::store) copy: CopyEnd,
    /// The number, at the node it asks, of the last waiting input that one told it of; none before
    /// the first.
    pub(in crate::store) input: Option<u64>,
}

/// A question for what follows copies of trees.
#[derive(Debug, Serialize, Deserialize)]
pub(in crate::store) struct NextQuestion {
    /// How far the copies have come.
    pub(in crate::store) copies: Vec<Progress>,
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

/// What follows what the copy has, or what the same answer brought before.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(in crate::store) enum Next {
    /// The next commit, with the one right before it.
    Commit {
        told: ToldCommit,
        /// The complete plans its facts name, in their order.
        plans: Vec<ContextPlan>,
    },
    /// An input that waits for the tree, once the copy has every commit.
    Input {
        /// The copy it waits on at the node that tells of it.
        on: AcceptedOn,
        /// Its number there, in the order that node accepted them.
        number: u64,
        event: Box<Event>,
    },
    /// The next commit cannot be given, for this reason, now or when asked again.
    NotGiven(String),
}

/// The trees this node has, as the other members reach them.
pub(in crate::store) struct Trees {
    database: Ordered<Database>,
    /// Where the database tells which trees got a commit or an input.
    changes: broadcast::Sender<SessionId>,
    /// How far the other members have come with trees, as each last said in a question.
    copies: watch::Sender<BTreeMap<(NodeId, SessionId), Progress>>,
}

impl Trees {
    /// The trees in `database`, which tells of each commit to one and each input on `changes`.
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

    /// Wait until `member` said that its copy of the tree of `root` ends at `end`, and that it was
    /// told of the waiting input numbered `input`, if one is given.
    pub(super) async fn until_copied(
        &self,
        member: NodeId,
        root: SessionId,
        end: Option<TreePos>,
        input: Option<u64>,
    ) {
        let there = |copies: &BTreeMap<_, Progress>| {
            let progress = copies.get(&(member, root));
            progress.is_some_and(|progress| progress.copy.last == end && progress.input >= input)
        };
        // The sender is this node's own, so the wait ends only once the copy is there.
        let _ = self.copies.subscribe().wait_for(there).await;
    }

    /// Remember how far `member` has come with `copies`.
    fn remember(&self, member: NodeId, copies: &[Progress]) {
        self.copies.send_modify(|known| {
            let progress = copies.iter();
            known.extend(progress.map(|progress| ((member, progress.copy.root), *progress)));
        });
    }

    /// Accept `inputs`, which `from` gave this node, as any others are, in one transaction, so
    /// their Sessions see them together.
    ///
    /// None are taken when the copy they were accepted `on` has something this node does not.
    pub(super) async fn accept(
        &self,
        from: NodeId,
        on: AcceptedOn,
        inputs: Vec<Event>,
    ) -> Result<Option<Vec<Accepted>>, StoreError> {
        let accept =
            move |database: &mut Database| accept::handed_over(database, from, on, &inputs);
        self.database.write(accept).await
    }

    /// The answer to the question `body` of `member`: what follows the copies it names, once
    /// something does when it waits for that.
    ///
    /// None when this node cannot read the question or give an answer.
    pub(super) async fn answer(&self, member: NodeId, body: &[u8]) -> Option<Vec<u8>> {
        let answered = async {
            let NextQuestion {
                copies: asked,
                waits,
            } = serde_json::from_slice(body).backend()?;
            self.remember(member, &asked);
            // Listened to before the trees are read, so nothing after that is missed.
            let mut changes = SessionChanges::of(&self.changes);
            loop {
                let told = self.next_of_each(member, &asked).await?;
                if !told.is_empty() || !waits {
                    return tokio::task::spawn_blocking(move || compress(told.as_bytes()))
                        .await
                        .backend()?;
                }
                changes
                    .next_among(|root| asked.iter().any(|progress| progress.copy.root == root))
                    .await;
            }
        };
        answered
            .await
            .inspect_err(
                |error| tracing::error!(%error, "a member's question for trees was not answered"),
            )
            .ok()
    }

    /// What comes next for each of the `copies` of `member`: one [`CopyNext`] after another, as
    /// many as an answer takes.
    ///
    /// The trees take turns, a commit or an input each, so one with much to tell keeps no other
    /// waiting.
    async fn next_of_each(
        &self,
        member: NodeId,
        copies: &[Progress],
    ) -> Result<String, StoreError> {
        let mut answer = String::new();
        let mut waiting: VecDeque<_> = copies.iter().copied().collect();
        while let Some(progress) = waiting.pop_front() {
            let root = progress.copy.root;
            let (told, then) = match self.next_of(member, progress).await {
                Ok(None) => continue,
                Ok(Some((told, then))) => (told, Some(then)),
                Err(error) => {
                    let next = Next::NotGiven(error.to_string());
                    (encode(&CopyNext { root, next })?, None)
                }
            };
            if answer.len() + told.len() > ANSWER_MAX_BYTES {
                break;
            }
            answer.push_str(&told);
            waiting.extend(then);
        }
        Ok(answer)
    }

    /// What comes next for the copy of `member` that has made this `progress`; none when nothing does
    /// yet.
    ///
    /// It is the [`CopyNext`] that brings it, with how far the copy has come then. Fails when it
    /// cannot be read whole, or takes more than an answer carries.
    async fn next_of(
        &self,
        member: NodeId,
        progress: Progress,
    ) -> Result<Option<(String, Progress)>, StoreError> {
        let root = progress.copy.root;
        // Both are read at once, so whatever an input points at is before it.
        let follows = move |connection: &_| follows(connection, member, progress);
        let (next, then) = match self.database.read(follows).await? {
            None => return Ok(None),
            Some(Follows::Commit(told)) => {
                let copy = CopyEnd {
                    last: Some(told.commit.pos),
                    ..progress.copy
                };
                let mut plans = Vec::new();
                for plan in told.commit.change.facts().filter_map(EntryBody::plan) {
                    plans.push(plans::recorded(&self.database, plan).await?);
                }
                (Next::Commit { told, plans }, Progress { copy, ..progress })
            }
            Some(Follows::Input { number, event }) => {
                let on = AcceptedOn {
                    root,
                    last: progress.copy.last,
                };
                let then = Progress {
                    input: Some(number),
                    ..progress
                };
                (Next::Input { on, number, event }, then)
            }
        };
        let told = encode(&CopyNext { root, next })?;
        if told.len() > ANSWER_MAX_BYTES {
            return Err(StoreError::backend(format!(
                "what follows {:?} in tree {root} takes {} bytes, and an answer between nodes \
                 carries at most {ANSWER_MAX_BYTES}",
                progress.copy.last,
                told.len()
            )));
        }
        Ok(Some((told, then)))
    }
}

/// What follows a copy of a tree at the node that is asked.
enum Follows {
    Commit(ToldCommit),
    Input { number: u64, event: Box<Event> },
}

/// What follows the copy of `member` that has made this `progress`, in the database of the node it
/// asks.
///
/// An input that came from the member is left out: it has that one itself.
fn follows(
    connection: &Connection,
    member: NodeId,
    progress: Progress,
) -> Result<Option<Follows>, StoreError> {
    let root = progress.copy.root;
    if let Some(told) = tree_commits::next(connection, progress.copy)? {
        return Ok(Some(Follows::Commit(told)));
    }
    // A copy that has less, or something else, has yet to hear where the tree goes on.
    if tree_commits::last(connection, root)? != progress.copy.last {
        return Ok(None);
    }
    let waiting = accept::waiting_inputs(connection, root, progress.input, Some(member))?;
    let next = waiting.into_iter().next();
    Ok(next.map(|(number, event)| Follows::Input {
        number,
        event: Box::new(event),
    }))
}

impl SessionExchange {
    /// The answer of `member` to `question`: what follows each copy, each tree's in order.
    ///
    /// When the question waits, the answer comes as soon as there is something, for as long as the
    /// connection lasts, and dropping the future gives the question up. Otherwise it comes at once,
    /// and may be that there is nothing. An answer this node does not read counts as no answer.
    pub(in crate::store) async fn what_follows(
        &self,
        member: NodeId,
        question: &NextQuestion,
    ) -> Result<Vec<CopyNext>, Unreached> {
        let unanswered = |error: StoreError| Unreached::Unanswered {
            reason: error.to_string(),
        };
        let question = encode(question).map_err(unanswered)?;
        let answer = self.ask(member, Kind::Next, &question).await?;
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
