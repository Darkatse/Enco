//! What the store tells those that follow the control plane on this node.
//!
//! It is how far the store has applied, which nodes the Space has records of and which of them
//! vote, who holds each channel account, and that this node was removed from the Space. All are
//! told after each transaction that applies entries or installs a snapshot, and are read from the
//! database in one transaction. The position is a hint to look again: what changed is in the
//! database, and a follower reads it there. The nodes and the accounts are the records themselves
//! as of that position, for whoever takes them as given.
//!
//! The nodes are told twice. What this node does as a member goes by those it has applied: what it
//! proposes and records, whose content it asks for and whose Sessions it follows. How it stands
//! with the others goes by the newest it has seen, which may be those another member gave it: whom
//! its link connects with, whether a command can be decided now, what its status lists, and what it
//! gives a member that asks. A node that was away long enough could not take the log otherwise,
//! from members it has no record of.
use super::{machine, quorums::Quorums};
use crate::store::{BackendResult, FoundedError, control, database};
use enco_core::{AbsenceId, ChannelAccount, FullMember, Member, NodeId};
use enco_kernel::StoreError;
use enco_space::{AccountRecord, MemberRecord, MemberState};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

/// The nodes the Space has records of, and which of them vote, as of a position in its log.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnownNodes {
    /// The index of a log entry that they are the state after; none before the first. Of two, the
    /// one with the later entry is the newer.
    pub as_of: Option<u64>,
    /// The Space's members, in node-identity order; none before the Space is founded.
    pub members: Vec<Member>,
    /// The members that are to vote on the order of commands, as the owner named them.
    pub voters: BTreeSet<NodeId>,
    /// Whose votes count, which follows the change to `voters` a moment later.
    pub quorums: Quorums,
    /// The nodes that were removed from the Space, each with the record it had, in node-identity
    /// order.
    pub removed: Vec<Member>,
    /// The absence each node is in that is recorded as out of contact, a removed one's included.
    pub absent: BTreeMap<NodeId, AbsenceId>,
}

impl KnownNodes {
    /// The nodes of `records`, each where its state puts it, of which `quorums` vote, after the
    /// entry `as_of`.
    pub(super) fn of(records: Vec<MemberRecord>, quorums: Quorums, as_of: Option<u64>) -> Self {
        let mut nodes = Self {
            as_of,
            quorums,
            ..Self::default()
        };
        for record in records {
            let absent = record.absent();
            nodes
                .absent
                .extend(absent.map(|absence| (absence.node, absence)));
            let MemberRecord { member, state, .. } = record;
            match state {
                MemberState::Voting => {
                    nodes.voters.insert(member.node);
                    nodes.members.push(member);
                }
                MemberState::Following => nodes.members.push(member),
                MemberState::Removed(_) => nodes.removed.push(member),
            }
        }
        nodes
    }

    /// Whether all else is the same as in `other`, whichever entry each is the state after.
    fn is_same_as(&self, other: &Self) -> bool {
        let Self {
            as_of: _,
            members,
            voters,
            quorums,
            removed,
            absent,
        } = self;
        *members == other.members
            && *voters == other.voters
            && *quorums == other.quorums
            && *removed == other.removed
            && *absent == other.absent
    }

    /// Whether the change to `voters` is still under way: until it is complete, those that voted
    /// before are needed as well.
    pub(crate) fn voters_changing(&self) -> bool {
        !self.quorums.settled_on(&self.voters)
    }

    /// The record of `node`; none when it is no member.
    pub fn member(&self, node: NodeId) -> Option<&Member> {
        self.members.iter().find(|member| member.node == node)
    }

    /// The members that are full nodes, in node-identity order.
    pub(in crate::store) fn full_nodes(&self) -> impl Iterator<Item = FullMember<'_>> + Clone {
        self.members.iter().filter_map(Member::as_full)
    }
}

/// Who holds each channel account that a node ever held, by the account.
pub(in crate::store) type AccountRecords = Arc<BTreeMap<ChannelAccount, AccountRecord>>;

/// What the database has applied of the Space: how far, and what whoever follows is told as of that
/// position.
pub(in crate::store) struct AppliedSpace {
    /// The index of the last log entry applied; none before the first.
    pub(in crate::store) applied: Option<u64>,
    /// Whose votes count in the Raft group.
    pub(in crate::store) quorums: Quorums,
    /// The record of every node that is or was a member, in node-identity order; none before the
    /// Space is founded.
    pub(in crate::store) records: Option<Vec<MemberRecord>>,
    /// Who holds the channel accounts.
    accounts: AccountRecords,
}

impl AppliedSpace {
    /// Read all of it in the caller's transaction.
    ///
    /// Fails when the Space was founded at another version than this host speaks.
    pub(in crate::store) fn read(connection: &Connection) -> Result<Self, FoundedError> {
        Ok(Self {
            applied: machine::applied(connection)?.map(|applied| applied.index()),
            quorums: machine::quorums(connection)?,
            records: control::founded_records(connection)?,
            accounts: Arc::new(control::accounts::read(connection)?),
        })
    }

    fn into_nodes(self) -> Arc<KnownNodes> {
        let records = self.records.unwrap_or_default();
        Arc::new(KnownNodes::of(records, self.quorums, self.applied))
    }
}

/// What the store publishes of the control plane it has applied.
#[derive(Clone)]
pub(in crate::store) struct Published {
    applied: watch::Sender<Option<u64>>,
    applied_nodes: watch::Sender<Arc<KnownNodes>>,
    /// Those of `applied_nodes`, or newer ones that another member gave this node.
    newest_nodes: watch::Sender<Arc<KnownNodes>>,
    accounts: watch::Sender<AccountRecords>,
    /// Cancelled once this node knows that it was removed from the Space.
    removed: CancellationToken,
}

impl Published {
    /// What `space` holds, as the caller's transaction read it, of a node that does not know of
    /// its own removal.
    pub(in crate::store) fn from_space(space: AppliedSpace) -> Self {
        let applied = space.applied;
        let accounts = Arc::clone(&space.accounts);
        let nodes = space.into_nodes();
        Self {
            applied: watch::Sender::new(applied),
            accounts: watch::Sender::new(accounts),
            applied_nodes: watch::Sender::new(Arc::clone(&nodes)),
            newest_nodes: watch::Sender::new(nodes),
            removed: CancellationToken::new(),
        }
    }

    /// What the database behind `connection` holds now.
    ///
    /// Fails when its Space was founded at another version than this host speaks. A replica
    /// starts only with what this gives, so none runs over such a database.
    pub(in crate::store) fn read(connection: &mut Connection) -> Result<Self, FoundedError> {
        let tx = connection.transaction().backend()?;
        Ok(Self::from_space(AppliedSpace::read(&tx)?))
    }

    /// Tell the followers what the database behind `connection` holds now.
    ///
    /// The nodes are told before the position, so whoever wakes for the position finds those that
    /// go with it. The accounts are told before the nodes, so a node that reads that it is back
    /// knows by then which accounts were taken over from it.
    pub(super) fn publish(&self, connection: &mut Connection) -> Result<(), StoreError> {
        let tx = connection.transaction().backend()?;
        let space = AppliedSpace::read(&tx).map_err(FoundedError::into_store)?;
        let removed = database::is_removed(&tx)?;
        let applied = space.applied;
        self.accounts.send_if_modified(|accounts| {
            let changed = *accounts != space.accounts;
            *accounts = Arc::clone(&space.accounts);
            changed
        });
        let nodes = space.into_nodes();
        take_newer(&self.applied_nodes, Arc::clone(&nodes));
        self.offer_nodes(nodes);
        self.applied.send_replace(applied);
        if removed {
            self.removed.cancel();
        }
        Ok(())
    }

    /// The index of the last log entry applied, none before the first; it changes with every
    /// transaction that applies entries or installs a snapshot.
    pub(in crate::store) fn applied(&self) -> watch::Receiver<Option<u64>> {
        self.applied.subscribe()
    }

    /// The nodes the Space has records of, as this node has applied them; none before the Space is
    /// founded here.
    ///
    /// Whoever follows them is woken when more than their position changes.
    pub(in crate::store) fn applied_nodes(&self) -> watch::Receiver<Arc<KnownNodes>> {
        self.applied_nodes.subscribe()
    }

    /// Who holds each channel account, as this node has applied it.
    pub(in crate::store) fn accounts(&self) -> watch::Receiver<AccountRecords> {
        self.accounts.subscribe()
    }

    /// Take `nodes`, the records another member gave or this node has applied, as the newest unless
    /// this node has seen later ones.
    pub(super) fn offer_nodes(&self, nodes: Arc<KnownNodes>) {
        take_newer(&self.newest_nodes, nodes);
    }

    /// The newest records of the Space's nodes that this node has seen, which say how it stands
    /// with them.
    ///
    /// They are those it has applied, or later ones that another member gave it since it started.
    /// Whoever follows them is woken when more than their position changes.
    pub(in crate::store) fn newest_nodes(&self) -> watch::Receiver<Arc<KnownNodes>> {
        self.newest_nodes.subscribe()
    }

    /// What is cancelled once this node knows that it was removed from the Space.
    ///
    /// The database holds it from then on, so its store is not opened again; it is cancelled
    /// all the same when that could not be written.
    pub(in crate::store) fn removed(&self) -> &CancellationToken {
        &self.removed
    }
}

/// Have `kept` hold `nodes` when they are the newer, and wake whoever follows it when they differ
/// in more than their position.
///
/// Newer and different are two questions: entries applied at once may change a record and change it
/// back. The records then read as before, and still take the place of any from in between.
fn take_newer(kept: &watch::Sender<Arc<KnownNodes>>, nodes: Arc<KnownNodes>) {
    kept.send_if_modified(|held| {
        if nodes.as_of <= held.as_of {
            return false;
        }
        let differ = !nodes.is_same_as(held);
        *held = nodes;
        differ
    });
}
