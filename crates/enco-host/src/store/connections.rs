//! The connection of each channel account: what its holder commits, in the order it did, and the
//! state that the last commit led to.
//!
//! Its commits are numbered as those to a tree are, and other nodes copy them in the same way. A
//! copy that is behind goes straight to the latest state, for each state is whole; what the
//! connection handled it takes one by one. It has that state only once it has every commit up to the
//! one that led to it, so its last commits may be later than the state it has. A node that takes the
//! account over goes on from that state, and what those commits say was handled is so all the same.
use super::{
    BackendResult, FullNodeStore, accept, changes::SessionTransaction, control, encode, rows,
    signed,
};
use crate::{limits::RECENT_DELIVERY_FAILURES, sqlite::optional_document};
use enco_core::*;
use enco_kernel::{ConnectionWrite, Handled, SessionChange, StoreError};
use enco_space::{AccountRecord, FollowStep, Told, follow};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

/// One commit to a connection, without the state it led to.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct ConnectionCommit {
    /// Where it stands.
    pub(super) pos: CommitPos,
    /// What the connection was done with; none when only its state changed.
    pub(super) handled: Option<Handled>,
}

/// How far a node's copy of a connection goes, as the node asks for what follows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct ConnectionEnd {
    pub(super) account: ChannelAccount,
    /// The hold the account is in as far as the node knows, which is told of no commit of a later
    /// one.
    pub(super) hold: Epoch,
    /// The last commit to it the node has; none before the first.
    pub(super) last: Option<CommitPos>,
}

/// Write what this node committed as the holder of the account, where `write` says in which hold.
///
/// Fails with [`StoreError::AccountNotHeld`] when it does not hold the account in that hold. How
/// long it was out of contact is no matter: what it writes is what happened, and what it sends the
/// service goes by its [`ChannelHold`](enco_kernel::ChannelHold).
pub(super) fn write_as_holder(
    tx: &mut SessionTransaction<'_>,
    write: &ConnectionWrite,
) -> Result<(), StoreError> {
    let ConnectionWrite {
        account,
        held,
        state,
        handled,
    } = write;
    let record = control::accounts::of(tx, account)?;
    let own = Binding {
        node: tx.node(),
        epoch: *held,
    };
    if record.and_then(|record| record.binding()) != Some(own) {
        return Err(StoreError::AccountNotHeld {
            account: account.clone(),
            epoch: *held,
        });
    }
    let commit = ConnectionCommit {
        pos: CommitPos::after(last(tx, account)?, *held),
        handled: handled.clone(),
    };
    append(tx, account, &commit)?;
    set_state(tx, account, commit.pos, state)
}

/// Make `state`, which the commit at `pos` led to, the one the connection of `account` has.
pub(super) fn set_state(
    connection: &Connection,
    account: &ChannelAccount,
    pos: CommitPos,
    state: &serde_json::Value,
) -> Result<(), StoreError> {
    connection
        .execute(
            "INSERT INTO connections(account,epoch,number,state) VALUES (?,?,?,?)
             ON CONFLICT(account) DO UPDATE
             SET epoch=excluded.epoch,number=excluded.number,state=excluded.state",
            params![
                account.as_str(),
                signed(pos.epoch.0)?,
                signed(pos.number)?,
                encode(state)?
            ],
        )
        .backend()?;
    Ok(())
}

/// Write `commit`, the next to the connection of `account`.
pub(super) fn append(
    tx: &mut SessionTransaction<'_>,
    account: &ChannelAccount,
    commit: &ConnectionCommit,
) -> Result<(), StoreError> {
    tx.execute(
        "INSERT INTO connection_commits(account,epoch,number,handled) VALUES (?,?,?,?)",
        params![
            account.as_str(),
            signed(commit.pos.epoch.0)?,
            signed(commit.pos.number)?,
            commit.handled.as_ref().map(encode).transpose()?,
        ],
    )
    .backend()?;
    tx.connection_changed();
    Ok(())
}

/// Take away every commit to the connection of `account` after `kept`, or all of them: a takeover
/// leaves them out.
pub(super) fn cut(
    connection: &Connection,
    account: &ChannelAccount,
    kept: Option<CommitPos>,
) -> Result<(), StoreError> {
    let (epoch, number) = rows::commit_columns(kept)?;
    connection
        .execute(
            "DELETE FROM connection_commits WHERE account=? AND (epoch,number)>(?,?)",
            params![account.as_str(), epoch, number],
        )
        .backend()?;
    Ok(())
}

/// What `node`, whose database this is, does as it is `told` of a commit to the connection of
/// `record`'s account.
pub(super) fn step(
    connection: &Connection,
    node: NodeId,
    record: &AccountRecord,
    told: Told,
) -> Result<FollowStep, StoreError> {
    let last = last(connection, &record.account)?;
    let shared = match told.previous {
        Some(previous) => last_through(connection, &record.account, previous)?,
        None => None,
    };
    Ok(follow(node, record.hold, last, shared, told))
}

/// Where the copies end that this node has of the connections `holder` holds, or held last.
pub(super) fn ends(
    connection: &Connection,
    holder: NodeId,
) -> Result<Vec<ConnectionEnd>, StoreError> {
    let accounts = control::accounts::read(connection)?.into_values();
    let held = accounts.filter(|record| record.hold.node == holder);
    held.map(|record| end(connection, &record)).collect()
}

/// Where this node's copy of the connection of `record`'s account ends.
pub(super) fn end(
    connection: &Connection,
    record: &AccountRecord,
) -> Result<ConnectionEnd, StoreError> {
    Ok(ConnectionEnd {
        account: record.account.clone(),
        hold: record.hold.epoch,
        last: last(connection, &record.account)?,
    })
}

/// The last commit to the connection of `account` this node has; none before the first.
pub(super) fn last(
    connection: &Connection,
    account: &ChannelAccount,
) -> Result<Option<CommitPos>, StoreError> {
    connection
        .query_row(
            "SELECT epoch,number FROM connection_commits
             WHERE account=? ORDER BY epoch DESC,number DESC LIMIT 1",
            [account.as_str()],
            rows::commit_pos,
        )
        .optional()
        .backend()
}

/// The last commit to the connection of `account` this node has that does not stand after `end`.
pub(super) fn last_through(
    connection: &Connection,
    account: &ChannelAccount,
    end: CommitPos,
) -> Result<Option<CommitPos>, StoreError> {
    connection
        .query_row(
            "SELECT epoch,number FROM connection_commits
             WHERE account=? AND (epoch,number)<=(?,?) ORDER BY epoch DESC,number DESC LIMIT 1",
            params![account.as_str(), signed(end.epoch.0)?, signed(end.number)?],
            rows::commit_pos,
        )
        .optional()
        .backend()
}

/// The commits that follow the copy that ends as `end` says, in order, for as long as `take` takes
/// them.
pub(super) fn after(
    connection: &Connection,
    end: &ConnectionEnd,
    mut take: impl FnMut(ConnectionCommit) -> Result<bool, StoreError>,
) -> Result<(), StoreError> {
    let (epoch, number) = rows::commit_columns(end.last)?;
    let mut query = connection
        .prepare(
            "SELECT epoch,number,handled FROM connection_commits
             WHERE account=? AND (epoch,number)>(?,?) AND epoch<=? ORDER BY epoch,number",
        )
        .backend()?;
    let after = params![end.account.as_str(), epoch, number, signed(end.hold.0)?];
    let commits = query
        .query_map(after, |row| {
            Ok(ConnectionCommit {
                pos: rows::commit_pos(row)?,
                handled: optional_document(row, 2)?,
            })
        })
        .backend()?;
    for commit in commits {
        if !take(commit.backend()?)? {
            break;
        }
    }
    Ok(())
}

/// Whether the connection of `account` accepted `update` before.
fn update_seen(
    connection: &Connection,
    account: &ChannelAccount,
    update: &str,
) -> Result<bool, StoreError> {
    connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM connection_commits WHERE account=? AND update_key=?)",
            params![account.as_str(), update],
            |r| r.get(0),
        )
        .backend()
}

/// The Sessions among those that `among` names for which the connection of `account` delivers.
///
/// They took an input from the account. One is left out when the connection is done with it through
/// an entry that its Log still has, for nothing follows that entry.
fn sessions_to_follow(
    connection: &Connection,
    account: &ChannelAccount,
    among: SessionChange,
) -> Result<Vec<SessionId>, StoreError> {
    let one = match among {
        SessionChange::One(session) => Some(session.to_string()),
        SessionChange::Any => None,
    };
    connection
        .prepare(
            "SELECT id FROM sessions
             WHERE (?2 IS NULL OR id=?2)
               AND EXISTS (SELECT 1 FROM log WHERE account=?1 AND session_id=sessions.id)
               AND NOT EXISTS (
                 SELECT 1 FROM connection_commits AS done
                 JOIN log ON log.session_id=done.session
                   AND log.epoch=json_extract(done.handled,'$.session.end.epoch')
                   AND log.seq=json_extract(done.handled,'$.session.end.seq')
                 WHERE done.account=?1 AND done.session=sessions.id)",
        )
        .backend()?
        .query_map(params![account.as_str(), one], |row| rows::text(row, 0))
        .backend()?
        .collect::<Result<_, _>>()
        .backend()
}

/// Whether what came of `delivery` through `account` is recorded.
fn settled(
    connection: &Connection,
    account: &ChannelAccount,
    delivery: &Delivery,
) -> Result<bool, StoreError> {
    connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM connection_commits WHERE account=?1
               AND delivered=json_extract(?2,'$.session') || ' ' || json_extract(?2,'$.pos'))",
            params![account.as_str(), encode(delivery)?],
            |r| r.get(0),
        )
        .backend()
}

/// The state that the commit at `pos` to the connection of `account` led to; none when that is not
/// the one this node has.
pub(super) fn state_at(
    connection: &Connection,
    account: &ChannelAccount,
    pos: CommitPos,
) -> Result<Option<serde_json::Value>, StoreError> {
    connection
        .query_row(
            "SELECT state FROM connections WHERE account=? AND epoch=? AND number=?",
            params![account.as_str(), signed(pos.epoch.0)?, signed(pos.number)?],
            |r| rows::document(r, 0),
        )
        .optional()
        .backend()
}

/// The state this node has of the connection of `account`; none before the first.
fn state(
    connection: &Connection,
    account: &ChannelAccount,
) -> Result<Option<serde_json::Value>, StoreError> {
    connection
        .query_row(
            "SELECT state FROM connections WHERE account=?",
            [account.as_str()],
            |r| rows::document(r, 0),
        )
        .optional()
        .backend()
}

/// The latest failed or unknown deliveries, newest first, in commit order.
fn recent_failures(
    connection: &Connection,
    account: &ChannelAccount,
) -> Result<Vec<DeliverySettlement>, StoreError> {
    let mut query = connection
        .prepare(
            "SELECT handled->'$.delivery' FROM connection_commits
             WHERE account=? AND outcome IN ('failed', 'unknown')
             ORDER BY epoch DESC,number DESC LIMIT ?",
        )
        .backend()?;
    query
        .query_map(params![account.as_str(), RECENT_DELIVERY_FAILURES], |r| {
            rows::document(r, 0)
        })
        .backend()?
        .collect::<Result<Vec<_>, _>>()
        .backend()
}

/// The delivery to `target` whose confirmed parts include the protocol message `message`; none when
/// the Log does not have the entry it delivered any more.
fn delivered(
    connection: &Connection,
    account: &ChannelAccount,
    target: &str,
    message: &str,
) -> Result<Option<Delivery>, StoreError> {
    let settlement: Option<DeliverySettlement> = connection
        .query_row(
            "SELECT handled->'$.delivery' FROM connection_commits
             WHERE account=?1
               AND json_extract(handled,'$.delivery.delivery.target')=?2
               AND EXISTS (SELECT 1 FROM json_each(handled,'$.delivery.messages') WHERE value=?3)
               AND EXISTS (SELECT 1 FROM log
                           WHERE session_id=json_extract(handled,'$.delivery.delivery.session')
                             AND epoch=json_extract(handled,'$.delivery.delivery.pos.epoch')
                             AND seq=json_extract(handled,'$.delivery.delivery.pos.seq'))",
            params![account.as_str(), target, message],
            |r| rows::document(r, 0),
        )
        .optional()
        .backend()?;
    Ok(settlement.map(|settlement| settlement.delivery))
}

impl FullNodeStore {
    /// The state of the connection of `account`, as this node has it; none before the first.
    pub async fn connection_state(
        &self,
        account: &ChannelAccount,
    ) -> Result<Option<serde_json::Value>, StoreError> {
        let account = account.clone();
        let read = move |connection: &_| state(connection, &account);
        self.database.read(read).await
    }

    /// Whether the connection of `account` accepted `update` before, by what this node has.
    pub async fn connection_update_seen(
        &self,
        account: &ChannelAccount,
        update: &str,
    ) -> Result<bool, StoreError> {
        let (account, update) = (account.clone(), update.to_owned());
        let read = move |connection: &_| update_seen(connection, &account, &update);
        self.database.read(read).await
    }

    /// Whether a Session was given what `update` brought through `account`, by what this node has.
    ///
    /// It may have that and lack the commit that accepted the update: the one comes with the
    /// Session's tree, the other with the connection.
    pub(crate) async fn connection_update_given(
        &self,
        account: &ChannelAccount,
        update: &str,
    ) -> Result<bool, StoreError> {
        let input = EventId::of_channel_update(account, update);
        let read = move |connection: &_| accept::given(connection, input);
        self.database.read(read).await
    }

    /// The Sessions that the connection of `account` delivers for, as far as `among` names them.
    ///
    /// They took an input from the account, by their Logs here, whichever node gave it to them. One
    /// whose Log has ended is among them until the connection is done with it, through that end.
    pub async fn sessions_to_follow(
        &self,
        account: &ChannelAccount,
        among: SessionChange,
    ) -> Result<Vec<SessionId>, StoreError> {
        let account = account.clone();
        let read = move |connection: &_| sessions_to_follow(connection, &account, among);
        self.database.read(read).await
    }

    /// Whether what came of `delivery` through `account` is recorded, by what this node has.
    pub(crate) async fn delivery_settled(
        &self,
        account: &ChannelAccount,
        delivery: &Delivery,
    ) -> Result<bool, StoreError> {
        let (account, delivery) = (account.clone(), delivery.clone());
        let read = move |connection: &_| settled(connection, &account, &delivery);
        self.database.read(read).await
    }

    /// The latest deliveries of the connection of `account` that failed or whose outcome is
    /// unknown, newest first.
    pub(crate) async fn delivery_failures(
        &self,
        account: &ChannelAccount,
    ) -> Result<Vec<DeliverySettlement>, StoreError> {
        let account = account.clone();
        let read = move |connection: &_| recent_failures(connection, &account);
        self.database.read(read).await
    }

    /// The delivery through `account` to `target` whose confirmed parts include the protocol's
    /// `message`.
    ///
    /// None when there is none, or the Log does not have the entry it delivered any more.
    pub(crate) async fn delivered_message(
        &self,
        account: &ChannelAccount,
        target: &str,
        message: &str,
    ) -> Result<Option<Delivery>, StoreError> {
        let account = account.clone();
        let [target, message] = [target, message].map(str::to_owned);
        let read = move |connection: &_| delivered(connection, &account, &target, &message);
        self.database.read(read).await
    }
}
