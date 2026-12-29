//! What follows a node's copy of the connection of a channel account: the commits its holder made
//! since, and the state that the last of them led to.
//!
//! There may be more commits than are told at once, and the state comes with the last of all. It
//! reads on after everything they accepted, so a node that went on from it and lacked some of them
//! would pass over what those brought.
//!
//! A commit that accepted an update may have brought an input. The copy is to have the input before
//! the commit: a node that remembers the update and lacks the input would pass over the update when
//! the service gives it again. So whoever tells of the commit gives the input with it while it
//! waits. Once its Session has taken it, it is in the Session's Log, and the commit is told with
//! how far that tree goes: the copy takes the commit once it has as much of the tree.
use crate::{
    sqlite::Ordered,
    store::{
        Database, accept,
        connections::{self, ConnectionCommit, ConnectionEnd},
        encode, log, sessions,
        tree_commits::{self, AcceptedOn},
    },
};
use enco_core::{ChannelAccount, CommitPos, Event, EventId};
use enco_kernel::{Handled, StoreError};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// How many bytes of commits are told at once, or little more. The rest follow when the copy asks
/// again, which it does at once.
const COMMITS_BYTES: usize = 1024 * 1024;

/// What comes next for a copy of one connection.
#[derive(Debug, Serialize, Deserialize)]
pub(in crate::store) struct ConnectionNext {
    pub(in crate::store) account: ChannelAccount,
    /// The commit right before the first of `commits` where they were read; none for the
    /// connection's first.
    pub(in crate::store) previous: Option<CommitPos>,
    /// At least one, each right after the one before.
    pub(in crate::store) commits: Vec<CommitWithInput>,
    /// The state that the last of `commits` led to; none when it is not there to tell, as while
    /// more commits follow.
    pub(in crate::store) state: Option<Value>,
}

/// A commit to a connection with the input it brought, as one node tells another of them.
#[derive(Debug, Serialize, Deserialize)]
pub(in crate::store) struct CommitWithInput {
    #[serde(flatten)]
    pub(in crate::store) commit: ConnectionCommit,
    /// For each Session that was given it; empty when it brought none, or no Session will take that
    /// any more.
    pub(in crate::store) input: Vec<BroughtInput>,
}

/// An input that a commit to a connection brought, as one Session was given it.
#[derive(Debug, Serialize, Deserialize)]
pub(in crate::store) struct BroughtInput {
    /// The copy of its tree at the node that tells of it.
    pub(in crate::store) on: AcceptedOn,
    /// The input while it waits there; none once that copy shows it taken.
    pub(in crate::store) waiting: Option<Event>,
}

/// What follows in `database` for the copy that ends as `end` says; none when nothing does yet.
pub(super) async fn next_of_connection(
    database: &Ordered<Database>,
    end: &ConnectionEnd,
) -> Result<Option<ConnectionNext>, StoreError> {
    let end = end.clone();
    database
        .read(move |connection| next(connection, &end))
        .await
}

fn next(
    connection: &Connection,
    end: &ConnectionEnd,
) -> Result<Option<ConnectionNext>, StoreError> {
    let account = &end.account;
    let (mut commits, mut bytes) = (Vec::new(), 0);
    connections::after(connection, end, |commit| {
        let input = match &commit.handled {
            Some(Handled::Update(update)) => input(connection, account, update)?,
            Some(Handled::Delivery(_) | Handled::Session { .. }) | None => Vec::new(),
        };
        let commit = CommitWithInput { commit, input };
        bytes += encode(&commit)?.len();
        commits.push(commit);
        Ok(bytes < COMMITS_BYTES)
    })?;
    let Some((first, last)) = commits.first().zip(commits.last()) else {
        return Ok(None);
    };
    let before = first.commit.pos.before();
    let state = connections::state_at(connection, account, last.commit.pos)?;
    Ok(Some(ConnectionNext {
        account: account.clone(),
        previous: connections::last_through(connection, account, before)?,
        commits,
        state,
    }))
}

/// The input that `update` brought through `account`, as it is here now, for each Session that was
/// given it.
///
/// Empty when there is nothing to wait for: the update brought none, its Session refused it, or the
/// Session is archived, whose tree a node that joined later may not have.
fn input(
    connection: &Connection,
    account: &ChannelAccount,
    update: &str,
) -> Result<Vec<BroughtInput>, StoreError> {
    let id = EventId::of_channel_update(account, update);
    let taken = log::takers(connection, id)?.into_iter();
    let taken = taken.map(|session| (session, None));
    let waiting = accept::waiting(connection, id)?.into_iter();
    let waiting = waiting.map(|event| (event.session, Some(event)));
    let mut brought = Vec::new();
    for (session, waiting) in taken.chain(waiting) {
        if sessions::is_archived(connection, session)? {
            continue;
        }
        let root = sessions::recorded(connection, session)?.root;
        let last = tree_commits::last(connection, root)?;
        let on = AcceptedOn { root, last };
        brought.push(BroughtInput { on, waiting });
    }
    Ok(brought)
}
