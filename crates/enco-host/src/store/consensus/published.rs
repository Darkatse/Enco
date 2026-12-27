//! What the store tells those that follow the control plane on this node.
//!
//! It is how far the store has applied, which nodes the Space has records of, and that this node
//! was removed from it. All are told after each transaction that applies entries or installs a snapshot, and are
//! read from the database in one transaction. The position is a hint to look again: what
//! changed is in the database, and a follower reads it there. The nodes are the records
//! themselves as of that position, for those that take them as given: the link, which reads
//! nothing else of the control plane, and the replica's own tasks.
use super::machine;
use crate::store::{BackendResult, FoundedError, control, database};
use enco_core::{FullMember, Member};
use enco_kernel::StoreError;
use enco_space::{MemberRecord, MemberState};
use rusqlite::Connection;
use std::sync::Arc;
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

/// The nodes the Space has records of, as this node has applied them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KnownNodes {
    /// The Space's members, in node-identity order; none before the Space is founded.
    pub members: Vec<Member>,
    /// The nodes that were removed from the Space, each with the record it had, in node-identity
    /// order.
    pub removed: Vec<Member>,
}

impl KnownNodes {
    /// The nodes of `records`, each where its state puts it.
    fn of(records: Vec<MemberRecord>) -> Self {
        let mut nodes = Self::default();
        for MemberRecord { member, state } in records {
            match state {
                MemberState::Voting | MemberState::Following => nodes.members.push(member),
                MemberState::Removed(_) => nodes.removed.push(member),
            }
        }
        nodes
    }

    /// The members that are full nodes, in node-identity order.
    pub(in crate::store) fn full_nodes(&self) -> impl Iterator<Item = FullMember<'_>> + Clone {
        self.members.iter().filter_map(Member::as_full)
    }
}

/// What the database has applied of the Space: how far, and once the Space is founded, which
/// nodes it has records of as of that position.
pub(in crate::store) struct AppliedSpace {
    /// The index of the last log entry applied; none before the first.
    pub(in crate::store) applied: Option<u64>,
    /// The record of every node that is or was a member, in node-identity order; none before the
    /// Space is founded.
    pub(in crate::store) records: Option<Vec<MemberRecord>>,
}

impl AppliedSpace {
    /// Read both in the caller's transaction.
    ///
    /// Fails when the Space was founded at another version than this host speaks.
    pub(in crate::store) fn read(connection: &Connection) -> Result<Self, FoundedError> {
        Ok(Self {
            applied: machine::applied(connection)?.map(|applied| applied.index()),
            records: control::founded_records(connection)?,
        })
    }

    fn into_nodes(self) -> Arc<KnownNodes> {
        Arc::new(self.records.map(KnownNodes::of).unwrap_or_default())
    }
}

/// What the store publishes of the control plane it has applied.
#[derive(Clone)]
pub(in crate::store) struct Published {
    applied: watch::Sender<Option<u64>>,
    nodes: watch::Sender<Arc<KnownNodes>>,
    /// Cancelled once this node knows that it was removed from the Space.
    removed: CancellationToken,
}

impl Published {
    /// What `space` holds, as the caller's transaction read it, of a node that does not know of
    /// its own removal.
    pub(in crate::store) fn from_space(space: AppliedSpace) -> Self {
        Self {
            applied: watch::Sender::new(space.applied),
            nodes: watch::Sender::new(space.into_nodes()),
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
    /// The nodes are told only when they changed, and before the position, so whoever wakes
    /// for the position finds the nodes that go with it.
    pub(super) fn publish(&self, connection: &mut Connection) -> Result<(), StoreError> {
        let tx = connection.transaction().backend()?;
        let space = AppliedSpace::read(&tx).map_err(FoundedError::into_store)?;
        let removed = database::is_removed(&tx)?;
        let applied = space.applied;
        let nodes = space.into_nodes();
        self.nodes.send_if_modified(|published| {
            let changed = *published != nodes;
            if changed {
                *published = nodes;
            }
            changed
        });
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

    /// The nodes the Space has records of; none before the Space is founded here.
    pub(in crate::store) fn nodes(&self) -> watch::Receiver<Arc<KnownNodes>> {
        self.nodes.subscribe()
    }

    /// What is cancelled once this node knows that it was removed from the Space.
    ///
    /// The database holds it from then on, so its store is not opened again; it is cancelled
    /// all the same when that could not be written.
    pub(in crate::store) fn removed(&self) -> &CancellationToken {
        &self.removed
    }
}
