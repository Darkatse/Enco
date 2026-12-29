//! What follows a node's copy of a tree: the commits its holder made since, and after the last of
//! them the inputs that still wait for the tree.
//!
//! So whoever goes on with the tree once its holder is gone has those inputs.
use super::telling::{ANSWER_MAX_BYTES, ToldNext};
use crate::{
    sqlite::Ordered,
    store::{
        Database, accept, encode, plans,
        tree_commits::{self, AcceptedOn, ToldCommit, TreeEnd},
    },
};
use enco_core::{ContextPlan, EntryBody, Event, NodeId, SessionId};
use enco_kernel::StoreError;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

/// How far a node has come with a tree of the one it asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(in crate::store) struct TreeProgress {
    /// Where its copy ends.
    #[serde(flatten)]
    pub(in crate::store) copy: TreeEnd,
    /// The number, at the node it asks, of the last waiting input that one told it of; none before
    /// the first.
    pub(in crate::store) input: Option<u64>,
}

/// What comes next for a copy of one tree.
#[derive(Debug, Serialize, Deserialize)]
pub(in crate::store) struct TreeNext {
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

/// What comes next in `database` for the copy of `member` that has made this `progress`, and how
/// far the copy has come then; none when nothing does yet.
///
/// What cannot be read whole, or takes more than an answer carries, is told as not given, and the
/// copy cannot go on from there.
pub(super) async fn next_of_tree(
    database: &Ordered<Database>,
    member: NodeId,
    progress: TreeProgress,
) -> Result<Option<(String, Option<TreeProgress>)>, StoreError> {
    let root = progress.copy.root;
    Ok(match next(database, member, progress).await {
        Ok(next) => next.map(|(told, then)| (told, Some(then))),
        Err(error) => {
            let next = Next::NotGiven(error.to_string());
            Some((encode(&ToldNext::Tree(TreeNext { root, next }))?, None))
        }
    })
}

/// As [`next_of_tree`], and fails when the copy cannot go on.
async fn next(
    database: &Ordered<Database>,
    member: NodeId,
    progress: TreeProgress,
) -> Result<Option<(String, TreeProgress)>, StoreError> {
    let root = progress.copy.root;
    // Both are read at once, so whatever an input points at is before it.
    let follows = move |connection: &_| follows(connection, member, progress);
    let (next, then) = match database.read(follows).await? {
        None => return Ok(None),
        Some(Follows::Commit(told)) => {
            let copy = TreeEnd {
                last: Some(told.commit.pos),
                ..progress.copy
            };
            let mut plans = Vec::new();
            for plan in told.commit.change.facts().filter_map(EntryBody::plan) {
                plans.push(plans::recorded(database, plan).await?);
            }
            (
                Next::Commit { told, plans },
                TreeProgress { copy, ..progress },
            )
        }
        Some(Follows::Input { number, event }) => {
            let on = AcceptedOn {
                root,
                last: progress.copy.last,
            };
            let then = TreeProgress {
                input: Some(number),
                ..progress
            };
            (Next::Input { on, number, event }, then)
        }
    };
    let told = encode(&ToldNext::Tree(TreeNext { root, next }))?;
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
    progress: TreeProgress,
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
