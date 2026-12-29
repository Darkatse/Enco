//! What a node that keeps copies asks of another, and what that one answers from its own.
//!
//! The question says how far each copy goes, and the answer brings what follows, as soon as
//! something does, or what there is now when the question does not wait. So the node that is asked
//! knows how far the other has come. A node answers from what it has, whether it holds it or keeps
//! copies itself.
//!
//! There is one question at a time between two nodes, and one that asked passes nothing on. So
//! however much there is to tell, a node gets it as fast as it takes it.
//!
//! Both are JSON; the format is part of what a Space version covers.
use super::{
    Kind, SessionExchange,
    connections::{ConnectionNext, next_of_connection},
    trees::{TreeNext, TreeProgress, next_of_tree},
    unanswered,
};
use crate::{
    link::{MESSAGE_MAX_BYTES, Unreached},
    sqlite::Ordered,
    store::{
        BackendResult, Database, accept,
        changes::ChangeSenders,
        connections::ConnectionEnd,
        encode,
        evidence::{compress, decompress},
        tree_commits::AcceptedOn,
    },
};
use enco_core::{ChannelAccount, CommitPos, Event, NodeId, SessionId};
use enco_kernel::{Accepted, SessionChanges, StoreError};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};
use tokio::sync::watch;

/// The most bytes an answer takes before it is compressed, so that it fits in a message however
/// little it compresses.
pub(super) const ANSWER_MAX_BYTES: usize = MESSAGE_MAX_BYTES - 64 * 1024;

/// A question for what follows the copies a node keeps.
#[derive(Debug, Serialize, Deserialize)]
pub(in crate::store) struct NextQuestion {
    /// How far its copies of trees have come.
    pub(in crate::store) trees: Vec<TreeProgress>,
    /// How far its copies of the connections of channel accounts have.
    pub(in crate::store) connections: Vec<ConnectionEnd>,
    /// Whether the answer waits until something follows one of them.
    pub(in crate::store) waits: bool,
}

impl NextQuestion {
    /// Whether it asks for nothing at all.
    pub(in crate::store) fn is_empty(&self) -> bool {
        self.trees.is_empty() && self.connections.is_empty()
    }
}

/// One thing that follows a copy, or what the same answer brought before.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(in crate::store) enum ToldNext {
    Tree(TreeNext),
    Connection(ConnectionNext),
}

/// What this node has, as it tells the other members of it.
pub(in crate::store) struct Telling {
    database: Ordered<Database>,
    /// Where the database tells what changed.
    changes: ChangeSenders,
    /// How far the other members have come, as each last said in a question.
    trees: watch::Sender<BTreeMap<(NodeId, SessionId), TreeProgress>>,
    connections: watch::Sender<BTreeMap<(NodeId, ChannelAccount), Option<CommitPos>>>,
}

impl Telling {
    /// What `database` has, which tells on `changes` whenever there is more.
    pub(in crate::store) fn new(database: Ordered<Database>, changes: ChangeSenders) -> Self {
        Self {
            database,
            changes,
            trees: watch::Sender::default(),
            connections: watch::Sender::default(),
        }
    }

    /// Wait until `member` said that its copy of the tree of `root` ends at `end`, and that it was
    /// told of the waiting input numbered `input`, if one is given.
    pub(in crate::store) async fn until_tree_copied(
        &self,
        member: NodeId,
        root: SessionId,
        end: Option<CommitPos>,
        input: Option<u64>,
    ) {
        let there = |trees: &BTreeMap<_, TreeProgress>| {
            let progress = trees.get(&(member, root));
            progress.is_some_and(|progress| progress.copy.last == end && progress.input >= input)
        };
        // The sender is this node's own, so the wait ends only once the copy is there.
        let _ = self.trees.subscribe().wait_for(there).await;
    }

    /// Wait until a member that `counts` said that its copy of the connection of `account` goes as
    /// far as `end`.
    ///
    /// This node holds the account, so no copy goes beyond by itself.
    pub(in crate::store) async fn until_connection_copied(
        &self,
        account: &ChannelAccount,
        end: Option<CommitPos>,
        counts: impl Fn(NodeId) -> bool,
    ) {
        let there = |connections: &BTreeMap<(NodeId, ChannelAccount), _>| {
            let mut copies = connections.iter();
            copies.any(|((member, copied), last)| {
                copied == account && *last >= end && counts(*member)
            })
        };
        // The sender is this node's own, as above.
        let _ = self.connections.subscribe().wait_for(there).await;
    }

    /// Remember how far `member` has come, as it says in `question`.
    fn remember(&self, member: NodeId, question: &NextQuestion) {
        self.trees.send_modify(|known| {
            let progress = question.trees.iter();
            known.extend(progress.map(|progress| ((member, progress.copy.root), *progress)));
        });
        self.connections.send_modify(|known| {
            let ends = question.connections.iter();
            known.extend(ends.map(|end| ((member, end.account.clone()), end.last)));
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
            let question: NextQuestion = serde_json::from_slice(body).backend()?;
            self.remember(member, &question);
            // Listened to before anything is read, so nothing after that is missed.
            let mut trees = SessionChanges::of(&self.changes.tree);
            let mut connections = self.changes.connection.subscribe();
            loop {
                let told = self.next_of_each(member, &question).await?;
                if !told.is_empty() || !question.waits {
                    return tokio::task::spawn_blocking(move || compress(told.as_bytes()))
                        .await
                        .backend()?;
                }
                let asked = |root| question.trees.iter().any(|tree| tree.copy.root == root);
                tokio::select! {
                    _ = trees.next_among(asked) => {}
                    // The sender is this node's own.
                    _ = connections.changed(), if !question.connections.is_empty() => {}
                }
            }
        };
        answered
            .await
            .inspect_err(
                |error| tracing::error!(%error, "what a member asked to be told was not read"),
            )
            .ok()
    }

    /// What comes next for each copy that `member` names in `question`: one [`ToldNext`] after
    /// another, as many as an answer takes.
    ///
    /// The trees take turns, a commit or an input each, so one with much to tell keeps no other
    /// waiting. The connections come after them, for a commit to one may wait for what is in a
    /// tree.
    async fn next_of_each(
        &self,
        member: NodeId,
        question: &NextQuestion,
    ) -> Result<String, StoreError> {
        let mut answer = String::new();
        let mut waiting: VecDeque<_> = question.trees.iter().copied().collect();
        while let Some(progress) = waiting.pop_front() {
            let next = next_of_tree(&self.database, member, progress).await?;
            let Some((told, then)) = next else {
                continue;
            };
            if answer.len() + told.len() > ANSWER_MAX_BYTES {
                return Ok(answer);
            }
            answer.push_str(&told);
            waiting.extend(then);
        }
        for end in &question.connections {
            // One that cannot be told keeps no other from being, and stays where it is.
            let told = match next_of_connection(&self.database, end).await {
                Ok(Some(next)) => encode(&ToldNext::Connection(next))?,
                Ok(None) => continue,
                Err(error) => {
                    let account = &end.account;
                    tracing::error!(%error, %account, "a member was not told of a channel account");
                    continue;
                }
            };
            if answer.len() + told.len() > ANSWER_MAX_BYTES {
                break;
            }
            answer.push_str(&told);
        }
        Ok(answer)
    }
}

impl SessionExchange {
    /// The answer of `member` to `question`: what follows each copy, that of each tree in order.
    ///
    /// When the question waits, the answer comes as soon as there is something, for as long as the
    /// connection lasts, and dropping the future gives the question up. Otherwise it comes at once,
    /// and may be that there is nothing. An answer this node does not read counts as no answer.
    pub(in crate::store) async fn what_follows(
        &self,
        member: NodeId,
        question: &NextQuestion,
    ) -> Result<Vec<ToldNext>, Unreached> {
        let question = encode(question).map_err(unanswered)?;
        let answer = self.ask(member, Kind::Next, &question).await?;
        decoded(answer).await.map_err(unanswered)
    }
}

/// What a member tells in its answer `bytes`; fails when they are not one.
async fn decoded(bytes: Vec<u8>) -> Result<Vec<ToldNext>, StoreError> {
    tokio::task::spawn_blocking(move || {
        serde_json::Deserializer::from_slice(&decompress(&bytes)?)
            .into_iter()
            .collect::<Result<_, _>>()
            .backend()
    })
    .await
    .backend()?
}
