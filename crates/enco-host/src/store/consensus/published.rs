//! What the store tells those that follow the control plane on this node: how far it has
//! applied, and who the members are.
//!
//! Both are told after each transaction that applies entries or installs a snapshot, and are
//! read from the database in one transaction. The position is a hint to look again: what
//! changed is in the database, and a follower reads it there. The members are the records
//! themselves as of that position, for those that take them as given: the link, which reads
//! nothing else of the control plane, and the voter's own tasks.
use super::tables;
use crate::store::{backend, control};
use enco_core::Member;
use enco_kernel::StoreError;
use rusqlite::Connection;
use std::sync::Arc;
use tokio::sync::watch;

/// The two things the store publishes of the control plane it has applied.
#[derive(Clone)]
pub(in crate::store) struct Published {
    applied: watch::Sender<Option<u64>>,
    members: watch::Sender<Arc<[Member]>>,
}

impl Published {
    /// What the database behind `connection` holds now.
    ///
    /// Fails when its Space was founded at another version than this host speaks. A voter
    /// starts only with what this gives, so none runs over such a database.
    pub(in crate::store) fn read(connection: &mut Connection) -> Result<Self, StoreError> {
        let (applied, members) = held(connection)?;
        Ok(Self {
            applied: watch::Sender::new(applied),
            members: watch::Sender::new(members),
        })
    }

    /// Tell the followers what the database behind `connection` holds now.
    ///
    /// The members are told only when they changed, and before the position, so whoever wakes
    /// for the position finds the members that go with it.
    pub(super) fn publish(&self, connection: &mut Connection) -> Result<(), StoreError> {
        let (applied, members) = held(connection)?;
        self.members.send_if_modified(|published| {
            let changed = *published != members;
            if changed {
                *published = members;
            }
            changed
        });
        self.applied.send_replace(applied);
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

/// The position applied and the members, read in one transaction; a Space that is not founded
/// has no members.
fn held(connection: &mut Connection) -> Result<(Option<u64>, Arc<[Member]>), StoreError> {
    let tx = connection.transaction().map_err(backend)?;
    let founded = control::founded(&tx)?;
    let applied = tables::applied(&tx)?.map(|applied| applied.index());
    let members = if founded {
        control::members(&tx)?.into()
    } else {
        Arc::default()
    };
    Ok((applied, members))
}
