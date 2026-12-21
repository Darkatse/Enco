//! What the store tells those that follow the control plane on this node: how far it has
//! applied, and who the members are.
//!
//! Both are told after each transaction that applies entries or installs a snapshot, and are
//! read from the database in one transaction. The position is a hint to look again: what
//! changed is in the database, and a follower reads it there. The members are the records
//! themselves as of that position, for those that take them as given: the link, which reads
//! nothing else of the control plane, and the replica's own tasks.
use super::machine;
use crate::store::{BackendResult, FoundedError, control};
use enco_core::Member;
use enco_kernel::StoreError;
use rusqlite::Connection;
use std::sync::Arc;
use tokio::sync::watch;

/// What the database has applied of the Space: how far, and once the Space is founded, who the
/// members are as of that position.
pub(in crate::store) struct AppliedSpace {
    /// The index of the last log entry applied; none before the first.
    pub(in crate::store) applied: Option<u64>,
    /// The members, in node-identity order; none before the Space is founded.
    pub(in crate::store) members: Option<Vec<Member>>,
}

impl AppliedSpace {
    /// Read both in the caller's transaction.
    ///
    /// Fails when the Space was founded at another version than this host speaks.
    pub(in crate::store) fn read(connection: &Connection) -> Result<Self, FoundedError> {
        Ok(Self {
            applied: machine::applied(connection)?.map(|applied| applied.index()),
            members: control::founded_members(connection)?,
        })
    }
}

/// The two things the store publishes of the control plane it has applied.
#[derive(Clone)]
pub(in crate::store) struct Published {
    applied: watch::Sender<Option<u64>>,
    members: watch::Sender<Arc<[Member]>>,
}

impl Published {
    /// What `space` holds, as the caller's transaction read it.
    pub(in crate::store) fn from_space(space: &AppliedSpace) -> Self {
        let members: Arc<[Member]> = space
            .members
            .as_deref()
            .map_or_else(Arc::default, Into::into);
        Self {
            applied: watch::Sender::new(space.applied),
            members: watch::Sender::new(members),
        }
    }

    /// What the database behind `connection` holds now.
    ///
    /// Fails when its Space was founded at another version than this host speaks. A replica
    /// starts only with what this gives, so none runs over such a database.
    pub(in crate::store) fn read(connection: &mut Connection) -> Result<Self, FoundedError> {
        let tx = connection.transaction().backend()?;
        Ok(Self::from_space(&AppliedSpace::read(&tx)?))
    }

    /// Tell the followers what the database behind `connection` holds now.
    ///
    /// The members are told only when they changed, and before the position, so whoever wakes
    /// for the position finds the members that go with it.
    pub(super) fn publish(&self, connection: &mut Connection) -> Result<(), StoreError> {
        let tx = connection.transaction().backend()?;
        let space = AppliedSpace::read(&tx).map_err(FoundedError::into_store)?;
        let members: Arc<[Member]> = space.members.map_or_else(Arc::default, Into::into);
        self.members.send_if_modified(|published| {
            let changed = *published != members;
            if changed {
                *published = members;
            }
            changed
        });
        self.applied.send_replace(space.applied);
        Ok(())
    }

    /// The index of the last log entry applied, none before the first; it changes with every
    /// transaction that applies entries or installs a snapshot.
    pub(in crate::store) fn applied(&self) -> watch::Receiver<Option<u64>> {
        self.applied.subscribe()
    }

    /// The Space's members, in node-identity order; none before the Space is founded here.
    pub(in crate::store) fn members(&self) -> watch::Receiver<Arc<[Member]>> {
        self.members.subscribe()
    }
}
