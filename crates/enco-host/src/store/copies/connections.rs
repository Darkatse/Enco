//! This node's copies of the connections of the channel accounts that other nodes hold.
//!
//! A copy takes what it is told in one transaction: the commits, the inputs they brought, and the
//! state, which comes with the last commit of all. A commit whose input is in the history of its
//! Session by now is not taken before this node has that history as well. So a node that remembers
//! an update has what the update brought, unless there is no more of that history to get: the rest
//! of the account does not wait for a tree whose copy stopped.
use super::{AdvanceError, StoppedCopies, lock};
use crate::{
    link::Unreached,
    sqlite::Ordered,
    store::{
        Database, SpaceStore, StoreError, accept,
        connections::{self, ConnectionEnd},
        control,
        exchange::Exchange,
        session_exchange::{
            BroughtInput, CommitWithInput, ConnectionNext, NextQuestion, SessionExchange, ToldNext,
        },
        tree_commits,
    },
};
use enco_core::{ChannelAccount, Epoch, Event, NodeId, SessionId};
use enco_space::{FollowStep, Told};
use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex},
};
use tokio_util::sync::CancellationToken;

/// The copies of connections, and what they need to advance.
pub(super) struct ConnectionCopies {
    node: NodeId,
    database: Ordered<Database>,
    exchange: Arc<Exchange>,
    /// What asks a member for the rest.
    sessions: Arc<SessionExchange>,
    stopped: Mutex<StoppedCopies<ChannelAccount>>,
}

/// What a copy did with what it was told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Taken {
    /// It took that, or takes none of it. There may be more to ask for.
    Done,
    /// Nothing yet: this node first needs more of the tree of this root.
    WaitsFor(SessionId),
}

impl ConnectionCopies {
    pub(super) fn new(space: &SpaceStore, sessions: Arc<SessionExchange>) -> Self {
        Self {
            node: space.member.node,
            database: space.database.clone(),
            exchange: Arc::clone(&space.exchange),
            sessions,
            stopped: Mutex::default(),
        }
    }

    /// Why the copy of the connection of `account`, which is in the hold `hold`, takes nothing
    /// more; none while it goes on.
    pub(super) fn stopped(&self, account: &ChannelAccount, hold: Epoch) -> Option<String> {
        let stopped = lock(&self.stopped);
        stopped.reason(account, hold).map(str::to_owned)
    }

    /// Where the copies end that follow `member`: those of the accounts it holds or held last,
    /// without the ones that stopped.
    pub(super) async fn to_follow(&self, member: NodeId) -> Result<Vec<ConnectionEnd>, StoreError> {
        let ends = move |connection: &_| connections::ends(connection, member);
        let mut ends = self.database.read(ends).await?;
        ends.retain(|end| !self.is_stopped(end));
        Ok(ends)
    }

    /// Whether the copy that ends as `end` says stopped in the hold the account is in now.
    fn is_stopped(&self, end: &ConnectionEnd) -> bool {
        self.stopped(&end.account, end.hold).is_some()
    }

    /// Have the copy of the connection of `account` take what `member` has after where it ends;
    /// none when it takes nothing.
    ///
    /// It does not wait for the trees that there is `no_more_of`.
    pub(super) async fn gather_from(
        &self,
        member: NodeId,
        account: &ChannelAccount,
        no_more_of: &BTreeSet<SessionId>,
    ) -> Result<Option<Taken>, StoreError> {
        let Some(end) = self.end(account).await? else {
            return Ok(None);
        };
        if self.is_stopped(&end) {
            return Ok(None);
        }
        let question = NextQuestion {
            trees: Vec::new(),
            connections: vec![end],
            waits: false,
        };
        let never = CancellationToken::new();
        let taken = async {
            let told = self.sessions.what_follows(member, &question).await?;
            let told = told.into_iter().find_map(|told| match told {
                ToldNext::Connection(next) => Some(next),
                ToldNext::Tree(_) => None,
            });
            match told {
                Some(next) => {
                    let taken = self.try_take(member, next, no_more_of, &never);
                    taken.await.map(Some)
                }
                None => Ok(None),
            }
        };
        match taken.await {
            Ok(taken) => Ok(taken),
            Err(AdvanceError::Unreached(unreached)) => {
                tracing::debug!(%member, %unreached, "a member did not tell all it has of an account");
                Ok(None)
            }
            // Another member may have more, and the holder itself may tell it later.
            Err(error) => {
                tracing::warn!(%member, %error, "not all that a member has of an account was taken");
                Ok(None)
            }
        }
    }

    /// Where the copy of the connection of `account` ends; none while no node ever held the
    /// account, or this one does.
    async fn end(&self, account: &ChannelAccount) -> Result<Option<ConnectionEnd>, StoreError> {
        let (node, account) = (self.node, account.clone());
        let end = move |connection: &_| {
            let record = control::accounts::of(connection, &account)?;
            let elsewhere = record.filter(|record| record.hold.node != node);
            let end = elsewhere.map(|record| connections::end(connection, &record));
            end.transpose()
        };
        self.database.read(end).await
    }

    /// Have the copy take what `member` told. One that cannot stops for as long as the account is
    /// in the hold `hold`, and says why.
    ///
    /// It does not wait for the trees that there is `no_more_of`. It takes nothing when `stop`
    /// comes before the content that the inputs name is here.
    pub(super) async fn take(
        &self,
        member: NodeId,
        hold: Epoch,
        told: ConnectionNext,
        no_more_of: &BTreeSet<SessionId>,
        stop: &CancellationToken,
    ) -> Result<Taken, Unreached> {
        let account = told.account.clone();
        match self.try_take(member, told, no_more_of, stop).await {
            Ok(taken) => Ok(taken),
            Err(AdvanceError::Unreached(unreached)) => Err(unreached),
            Err(error) => {
                let reason = error.to_string();
                tracing::error!(%account, %reason, "this node's copy of a channel account stopped");
                lock(&self.stopped).0.insert(account, (hold, reason));
                Ok(Taken::Done)
            }
        }
    }

    async fn try_take(
        &self,
        member: NodeId,
        told: ConnectionNext,
        no_more_of: &BTreeSet<SessionId>,
        stop: &CancellationToken,
    ) -> Result<Taken, AdvanceError> {
        let inputs = told.commits.iter().flat_map(|commit| &commit.input);
        let inputs = inputs.filter_map(|input| input.waiting.as_ref());
        let obtaining = self.exchange.obtain(member, inputs.flat_map(Event::blobs));
        let Some(obtained) = stop.run_until_cancelled(obtaining).await else {
            return Ok(Taken::Done);
        };
        obtained?;
        let (node, no_more_of) = (self.node, no_more_of.clone());
        let take =
            move |database: &mut Database| take_in(database, node, member, &told, &no_more_of);
        Ok(self.database.write(take).await?)
    }
}

/// Have the copy in `database`, which is that of `node`, take what `member` told, all or nothing.
///
/// It takes a commit without its input when that is in a tree that there is `no_more_of`.
fn take_in(
    database: &mut Database,
    node: NodeId,
    member: NodeId,
    told: &ConnectionNext,
    no_more_of: &BTreeSet<SessionId>,
) -> Result<Taken, StoreError> {
    let mut tx = database.session_transaction()?;
    let account = &told.account;
    let record = control::accounts::of(&tx, account)?;
    let ends = told.commits.first().zip(told.commits.last());
    let Some((record, (first, last))) = record.zip(ends) else {
        return Ok(Taken::Done);
    };
    let next = Told {
        pos: first.commit.pos,
        previous: told.previous,
    };
    let FollowStep::GoOn { kept, is_next } = connections::step(&tx, node, &record, next)? else {
        return Ok(Taken::Done);
    };
    connections::cut(&tx, account, kept)?;
    if is_next {
        for CommitWithInput { commit, input } in &told.commits {
            for BroughtInput { on, waiting } in input {
                if tree_commits::covers(&tx, *on)? {
                    let waiting = accept::encode_events(waiting.as_slice())?;
                    accept::events_in(&mut tx, &waiting, Some(member))?;
                } else if !no_more_of.contains(&on.root) {
                    return Ok(Taken::WaitsFor(on.root));
                }
            }
            connections::append(&mut tx, account, commit)?;
        }
        if let Some(state) = &told.state {
            connections::set_state(&tx, account, last.commit.pos, state)?;
        }
    }
    tx.commit()?;
    Ok(Taken::Done)
}
